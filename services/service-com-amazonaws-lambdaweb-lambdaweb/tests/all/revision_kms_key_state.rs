// SPDX-License-Identifier: CC0-1.0

//! The KMS key a web function revision would be encrypted under has to be a key the key
//! service would still encrypt with.
//!
//! RULE: a create that takes a customer managed KMS key for the resource it is about to
//! build resolves that key in the key service BEFORE it accepts the request, and refuses the
//! request — with the modelled client validation error, carrying the sentence the key
//! service states about that key — whenever the key is reported in a state that admits no
//! cryptographic use; a refused create stores nothing, so the revision list is exactly what
//! it was, and the identical call is accepted once the key is usable again. Lambda Web takes
//! such a key on both of its create paths: `CreateWebFunctionRevision.kmsKeyArn` and
//! `CreateWebFunction.revisionConfig.kmsKeyArn` ("the Amazon Resource Name (ARN) of the AWS
//! Key Management Service (AWS KMS) key used to encrypt the revision's code and environment
//! variables", `smithy_query(query="shape",shape="RevisionConfig")`), and both model
//! `ValidationException` at HTTP 400
//! (`smithy_query(query="operation",operation="CreateWebFunctionRevision")`).
//!
//! Three services have to agree for that to hold — this one decides the refusal, the key
//! service holds the key and its state, and the object store holds the deployment package an
//! accepted revision's build reads — and this crate's own harness mounts all three on ONE
//! engine ([`Emulator::with_object_store_and_key_service`]), which is why the suite reads the
//! rule here rather than in the router's cross-service target: that target links every
//! service crate of the workspace into one binary whose compiled code has to stay inside the
//! link budget, so a rule the owning crate can drive end to end belongs in the owning crate.
//!
//! The rows differ along what the rule generalises over — the key's STATE at the instant of
//! the call: a key the service reports as usable, one whose owner turned it off (the recorded
//! case), one whose deletion is scheduled, and the same key once it is usable again. Two
//! further cases span the other forms the member takes: an identifier the key service
//! resolves to no key at all, and no key named at all. Every expected message is computed
//! from the key the case created and the state the key service reported it in, never from a
//! value this suite wrote down.
//!
//! Every wait is a poll for the CONDITION the clock owes, never a sleep for a duration.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::revision_build_outcome::{archive, create_bucket, stage_object, BUCKET};
use super::revision_customer_managed_key::{kms, symmetric_key};
use super::web_function_lifecycle::{build_config, role_arn, Emulator, Reply};

/// The Region every request below is signed for, and therefore the Region of every key and
/// function it creates.
const REGION: &str = "us-east-1";

/// The key the deployment package every accepted revision is built from is staged under.
const PACKAGE_KEY: &str = "revision-key-state-application.zip";

/// The runtime every `runtimeConfig` below names (model pattern
/// `^[a-z][a-z0-9]*(\.[a-z0-9]+)*$`).
const RUNTIME: &str = "nodejs24.x";

/// `RevisionState$Active` — "ready to serve traffic".
const ACTIVE: &str = "Active";

/// The status both creates answer an accepted request with (`http {code: 202}` on each).
const ACCEPTED: u16 = 202;

/// The refusal both creates model for a request they will not accept.
const REFUSED: (u16, &str) = (400, "ValidationException");

/// `KeyState` values of the key service's model
/// (`smithy_query(query="shape",shape="KeyState")`), spelled out here rather than imported,
/// so a wrong constant in an implementation cannot make this suite pass.
const KEY_STATE_ENABLED: &str = "Enabled";
const KEY_STATE_DISABLED: &str = "Disabled";
const KEY_STATE_PENDING_DELETION: &str = "PendingDeletion";

/// An ARN shaped like a key of this account and Region that the key service holds no key
/// under. It satisfies `KmsKeyArn`'s own pattern
/// (`^arn:(aws[a-z-]*):kms:[a-z0-9-]+:[0-9]{12}:key/[a-z0-9-]+$`), so what refuses it is that
/// service's answer rather than the member's constraint.
const UNHELD_KEY: &str =
    "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000";

/// How often a wait looks again, and how long it keeps looking: the span a created revision
/// spends `Pending` is this service's own, so nothing here sleeps for it — the wait is on the
/// CONDITION, with a deadline generous enough that a loaded machine delays a case rather than
/// failing it.
const LOOK_AGAIN: Duration = Duration::from_millis(25);
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// What a row does to its key before the create is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outage {
    /// Nothing: the key stays as the key service created it.
    None,
    /// Its owner turns it off.
    Disabled,
    /// Its deletion is scheduled.
    DeletionScheduled,
    /// Turned off, then turned back on — the recovery the rule's last clause is about.
    DisabledThenEnabled,
}

/// One row: the key's state at the instant of the call, and what the create must answer.
struct Row {
    case: &'static str,
    outage: Outage,
    /// The `KeyState` the key service must report the key in once the row's outage is
    /// applied.
    state: &'static str,
    /// The tail of the sentence the create is refused with — the key's ARN followed by this —
    /// or `None` for a key the create must accept.
    refusal: Option<&'static str>,
}

/// The rows both tests drive: the class of key state, spanning what the rule generalises
/// over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a key the service reports as usable",
            outage: Outage::None,
            state: KEY_STATE_ENABLED,
            refusal: None,
        },
        Row {
            // The recorded case.
            case: "a key its owner turned off",
            outage: Outage::Disabled,
            state: KEY_STATE_DISABLED,
            refusal: Some("is disabled."),
        },
        Row {
            case: "a key whose deletion is scheduled",
            outage: Outage::DeletionScheduled,
            state: KEY_STATE_PENDING_DELETION,
            refusal: Some("is pending deletion."),
        },
        Row {
            case: "a key turned off and then turned back on",
            outage: Outage::DisabledThenEnabled,
            state: KEY_STATE_ENABLED,
            refusal: None,
        },
    ]
}

/// This service, the object store and the key service on one engine, with the package every
/// accepted revision is built from staged through the object store's own operations.
async fn emulator_with_a_staged_package() -> Emulator {
    let emulator = Emulator::with_object_store_and_key_service();
    create_bucket(&emulator).await;
    stage_object(
        &emulator,
        PACKAGE_KEY,
        archive(&[("index.js", b"module.exports = () => {};")]),
    )
    .await;
    emulator
}

/// Put `key_arn` into the state `outage` names, through the key service's OWN operations.
async fn apply(emulator: &Emulator, case: &str, key_arn: &str, outage: Outage) {
    let client = kms(emulator);
    match outage {
        Outage::None => {}
        Outage::Disabled => {
            let disabled = client.disable_key().key_id(key_arn).send().await;
            assert!(
                disabled.is_ok(),
                "case {case:?}: the key must be disabled, got {disabled:?}"
            );
        }
        Outage::DeletionScheduled => {
            let scheduled = client.schedule_key_deletion().key_id(key_arn).send().await;
            assert!(
                scheduled.is_ok(),
                "case {case:?}: the key's deletion must be scheduled, got {scheduled:?}"
            );
        }
        Outage::DisabledThenEnabled => {
            let disabled = client.disable_key().key_id(key_arn).send().await;
            assert!(
                disabled.is_ok(),
                "case {case:?}: the key must be disabled, got {disabled:?}"
            );
            let enabled = client.enable_key().key_id(key_arn).send().await;
            assert!(
                enabled.is_ok(),
                "case {case:?}: the key must be enabled again, got {enabled:?}"
            );
        }
    }
}

/// The `KeyState` the key service reports for `key_arn`, asserted to be `expected` — so a
/// row's setup is pinned on that service's own answer rather than assumed from the call that
/// changed it.
async fn key_state_is(emulator: &Emulator, case: &str, key_arn: &str, expected: &str) {
    let described = kms(emulator).describe_key().key_id(key_arn).send().await;
    let described =
        described.unwrap_or_else(|error| panic!("case {case:?}: the key is described, got {error:?}"));
    let reported = described
        .key_metadata()
        .and_then(|metadata| metadata.key_state())
        .map(|state| state.as_str().to_string())
        .unwrap_or_default();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the key service to report {key_arn} in KeyState {expected:?}, \
         got {reported:?}"
    );
}

/// The `revisionConfig`/`CreateWebFunctionRevision` body of a create, carrying `kmsKeyArn`
/// when the case names a key.
fn revision_body(function: &str, kms_key_arn: Option<&str>) -> Value {
    let mut body = json!({
        "buildConfig": build_config(RUNTIME, BUCKET, PACKAGE_KEY, None),
        "serviceConfig": { "executionRoleArn": role_arn(function) },
    });
    if let Some(key) = kms_key_arn {
        body["kmsKeyArn"] = json!(key);
    }
    body
}

/// `POST /web-functions/{functionName}/revisions`.
async fn create_revision(emulator: &Emulator, function: &str, kms_key_arn: Option<&str>) -> Reply {
    emulator
        .send(
            "POST",
            &format!("/web-functions/{function}/revisions"),
            REGION,
            Some(revision_body(function, kms_key_arn)),
        )
        .await
}

/// `PUT /web-functions` with an initial revision.
async fn create_function(emulator: &Emulator, name: &str, kms_key_arn: Option<&str>) -> Reply {
    emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": name,
                "revisionConfig": revision_body(name, kms_key_arn),
            })),
        )
        .await
}

/// Every revision id `ListWebFunctionRevisions` reports for `function` — what tells a
/// revision that was stored from one a refused create never made.
async fn listed_revisions(emulator: &Emulator, case: &str, function: &str) -> Vec<String> {
    let listed = emulator
        .send(
            "POST",
            &format!("/web-functions/{function}/list-revisions"),
            REGION,
            Some(json!({})),
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected ListWebFunctionRevisions to answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed
        .field("revisions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|revision| {
            revision
                .get("revisionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// `GET /web-functions/{name}/revisions/{revisionId}`, looked at again until the revision
/// reports `Active` — the state the clock owes it — or the deadline passes.
async fn settled_revision(
    emulator: &Emulator,
    case: &str,
    function: &str,
    revision_id: &str,
) -> Reply {
    let started = Instant::now();
    loop {
        let read = emulator
            .send(
                "GET",
                &format!("/web-functions/{function}/revisions/{revision_id}"),
                REGION,
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetWebFunctionRevision of {revision_id} to answer 200, got \
             {} with {:?}",
            read.status, read.body
        );
        if read.string("state").as_deref() == Some(ACTIVE) || started.elapsed() > SETTLE_DEADLINE {
            return read;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Assert `reply` is the modelled refusal naming `key_arn` and the state's own tail.
fn assert_refused(case: &str, key_arn: &str, tail: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error().as_str()),
        REFUSED,
        "case {case:?}: expected {REFUSED:?}, got {} {:?} with {:?}",
        reply.status,
        reply.error(),
        reply.body
    );
    let expected = format!("{key_arn} {tail}");
    assert_eq!(
        reply.string("message").as_deref(),
        Some(expected.as_str()),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.body
    );
}

#[tokio::test]
async fn a_revision_create_is_refused_exactly_when_its_key_admits_no_use() {
    // RULE, on the operation that adds a revision to a stored function: the create is
    // refused exactly when the key service reports the key in a state that admits no use,
    // with the sentence that service states about the key — and a refused create adds no
    // revision, while the identical call on a key that is usable again is accepted and
    // reports the key it was given.
    let emulator = emulator_with_a_staged_package().await;

    let function = "kms-key-state-revisions";
    let created = create_function(&emulator, function, None).await;
    assert_eq!(
        created.status, ACCEPTED,
        "setup: expected CreateWebFunction to answer {ACCEPTED}, got {} with {:?}",
        created.status, created.body
    );
    // The revisions that existed before any row ran: a refused create must leave exactly
    // these.
    let mut expected_revisions = listed_revisions(&emulator, "setup", function).await;
    assert_eq!(
        expected_revisions.len(),
        1,
        "setup: expected the create's own revision to be the only one, got {expected_revisions:?}"
    );

    for row in rows() {
        let key = symmetric_key(&emulator, row.case).await;
        apply(&emulator, row.case, &key, row.outage).await;
        key_state_is(&emulator, row.case, &key, row.state).await;

        let answered = create_revision(&emulator, function, Some(&key)).await;
        match row.refusal {
            Some(tail) => assert_refused(row.case, &key, tail, &answered),
            None => {
                assert_eq!(
                    answered.status, ACCEPTED,
                    "case {:?}: expected {ACCEPTED}, got {} with {:?}",
                    row.case, answered.status, answered.body
                );
                let revision_id = answered.string("revisionId").unwrap_or_default();
                assert!(
                    !revision_id.is_empty() && !expected_revisions.contains(&revision_id),
                    "case {:?}: expected a revision id distinct from {expected_revisions:?}, got \
                     {revision_id:?}",
                    row.case
                );
                assert_eq!(
                    answered.string("kmsKeyArn").as_deref(),
                    Some(key.as_str()),
                    "case {:?}: expected the create to report the key it was given, got {:?}",
                    row.case,
                    answered.body
                );
                // Read back through the service's own reader: the stored revision reports
                // the same key and settles `Active`.
                let settled = settled_revision(&emulator, row.case, function, &revision_id).await;
                assert_eq!(
                    (
                        settled.string("state").unwrap_or_default(),
                        settled.string("kmsKeyArn").unwrap_or_default()
                    ),
                    (ACTIVE.to_string(), key.clone()),
                    "case {:?}: expected the revision to settle {ACTIVE} under {key}, got {:?}",
                    row.case,
                    settled.body
                );
                expected_revisions.push(revision_id);
            }
        }

        let mut listed = listed_revisions(&emulator, row.case, function).await;
        listed.sort();
        let mut expected = expected_revisions.clone();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {:?}: expected the function to hold exactly {expected:?}, got {listed:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_function_create_applies_the_same_reading_to_its_revision_configs_key() {
    // RULE, on the OTHER entry point that takes a revision's key: `CreateWebFunction`
    // applies the same reading to `revisionConfig.kmsKeyArn`, and a refused create stores no
    // function at all.
    let emulator = emulator_with_a_staged_package().await;

    for (index, row) in rows().into_iter().enumerate() {
        let key = symmetric_key(&emulator, row.case).await;
        apply(&emulator, row.case, &key, row.outage).await;
        key_state_is(&emulator, row.case, &key, row.state).await;

        let name = format!("kms-key-state-function-{index}");
        let answered = create_function(&emulator, &name, Some(&key)).await;
        let read = emulator
            .send("GET", &format!("/web-functions/{name}"), REGION, None)
            .await;
        match row.refusal {
            Some(tail) => {
                assert_refused(row.case, &key, tail, &answered);
                assert_eq!(
                    read.status, 404,
                    "case {:?}: expected the refused create to store no function, got {} with \
                     {:?}",
                    row.case, read.status, read.body
                );
            }
            None => {
                assert_eq!(
                    answered.status, ACCEPTED,
                    "case {:?}: expected {ACCEPTED}, got {} with {:?}",
                    row.case, answered.status, answered.body
                );
                assert_eq!(
                    read.status, 200,
                    "case {:?}: expected GetWebFunction of the created function to answer 200, \
                     got {} with {:?}",
                    row.case, read.status, read.body
                );
                let revision_id = answered
                    .field("revision")
                    .and_then(|revision| revision.get("revisionId"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let settled = settled_revision(&emulator, row.case, &name, &revision_id).await;
                assert_eq!(
                    (
                        settled.string("state").unwrap_or_default(),
                        settled.string("kmsKeyArn").unwrap_or_default()
                    ),
                    (ACTIVE.to_string(), key.clone()),
                    "case {:?}: expected the initial revision to settle {ACTIVE} under {key}, got \
                     {:?}",
                    row.case,
                    settled.body
                );
            }
        }
    }
}

#[tokio::test]
async fn an_identifier_that_resolves_to_no_key_is_refused_and_naming_none_is_accepted() {
    // RULE, over the other two forms the member takes: an identifier the key service resolves
    // to NO key is refused with the sentence that service itself answered about it, and a
    // create naming no key at all has nothing to resolve and is accepted.
    let emulator = emulator_with_a_staged_package().await;

    let function = "kms-key-state-identifiers";
    let created = create_function(&emulator, function, None).await;
    assert_eq!(
        created.status, ACCEPTED,
        "setup: expected CreateWebFunction to answer {ACCEPTED}, got {} with {:?}",
        created.status, created.body
    );
    let before = listed_revisions(&emulator, "setup", function).await;

    // What the key service itself answers about this identifier, read here so the expected
    // sentence is that service's own rather than one this suite wrote.
    let described = kms(&emulator).describe_key().key_id(UNHELD_KEY).send().await;
    let refused = described.err().unwrap_or_else(|| {
        panic!("setup: expected the key service to refuse a describe of {UNHELD_KEY}")
    });
    let key_service_sentence = ::aws_sdk_kms::error::ProvideErrorMetadata::message(&refused)
        .unwrap_or_default()
        .to_string();
    assert!(
        !key_service_sentence.is_empty(),
        "setup: expected the key service to state a sentence about {UNHELD_KEY}, got {refused:?}"
    );

    let case = "an identifier that resolves to no key";
    let answered = create_revision(&emulator, function, Some(UNHELD_KEY)).await;
    assert_eq!(
        (answered.status, answered.error().as_str()),
        REFUSED,
        "case {case:?}: expected {REFUSED:?}, got {} {:?} with {:?}",
        answered.status,
        answered.error(),
        answered.body
    );
    assert_eq!(
        answered.string("message").as_deref(),
        Some(key_service_sentence.as_str()),
        "case {case:?}: expected the sentence the key service answered \
         ({key_service_sentence:?}), got {:?}",
        answered.body
    );
    let after = listed_revisions(&emulator, case, function).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the refused create to add no revision, got {after:?}"
    );

    let case = "a create naming no key at all";
    let answered = create_revision(&emulator, function, None).await;
    assert_eq!(
        answered.status, ACCEPTED,
        "case {case:?}: expected {ACCEPTED}, got {} with {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.string("kmsKeyArn"),
        None,
        "case {case:?}: expected no kmsKeyArn to be reported, got {:?}",
        answered.body
    );
    let after = listed_revisions(&emulator, case, function).await;
    assert_eq!(
        after.len(),
        before.len() + 1,
        "case {case:?}: expected exactly one revision more than {before:?}, got {after:?}"
    );
}
