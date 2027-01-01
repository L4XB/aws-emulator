// SPDX-License-Identifier: CC0-1.0

//! The customer-managed RUNTIME tree, end to end over HTTP.
//!
//! THE RULE pinned here: a runtime, its runtime versions and its runtime aliases are the
//! records this control plane keeps, and every operation computes its answer from them —
//! the create stores what the request asked for, each `Get…`/`List…` reports that record,
//! each `Delete…` "schedules" its resource into `PENDING_DELETION` for the
//! `RecoveryWindowInDays` the request named, `RestoreRuntime` "cancels a pending scheduled
//! deletion, returning the resource to the ACTIVE state", and a resource's state is what
//! decides which further calls it permits.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. The harness is the sibling connector suite's
//! ([`crate::network_connector_lifecycle`]), so the two families of this service are driven
//! one way rather than through two copies of a request helper; the one thing it does not
//! carry is a request HEADER, which the recovery window of every `Delete…` is bound to.
//!
//! Each case varies what the rule generalises over — which of the three resources, which
//! identifier form, which release state, which recovery window, how many items a page
//! carries — rather than repeating one example.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state::runtime as runtime_state;
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state::service_state;
use smithy_server_runtime::MultiServiceRouter;

use crate::network_connector_lifecycle::{
    at, call, emulator, emulator_with_engine, poll_until, signed_for, text, Answer, REGION,
};
use crate::runtime_instant_and_id_form::names_an_opaque_runtime_id;

/// How far in the future a case puts a due instant it wants NOT reached: long enough that
/// no call of a case can arrive after it.
const NOT_YET_DUE: Duration = Duration::from_secs(3_600);

/// Move the instant at which everything the clock owes the runtime `name` falls due — the
/// runtime itself, every version and every alias it parents — so a case can ask what a call
/// answers while a transition is still owed instead of racing the span the service chose.
///
/// Only the due INSTANT is touched: the state each record is in, and what the clock owes it,
/// stay exactly what the service itself wrote.
fn owed_changes_fall_due_at(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    case: &str,
    due: SystemTime,
) {
    let store = service_state(&**engine).expect("the shared engine holds this service's store");
    let mut store = store.lock();
    let runtime = store
        .runtimes
        .get_mut(name)
        .unwrap_or_else(|| panic!("the service stored a runtime named {name:?}"));
    let mut moved = 0;
    for pending in std::iter::once(&mut runtime.pending)
        .chain(runtime.versions.values_mut().map(|version| &mut version.pending))
        .chain(runtime.aliases.values_mut().map(|alias| &mut alias.pending))
    {
        if let Some(pending) = pending.as_mut() {
            pending.due = due;
            moved += 1;
        }
    }
    assert!(
        moved > 0,
        "case {case:?}: the call under test must leave the clock a change to owe {name:?}, \
         but no record carries one"
    );
}

/// The URI prefix every customer-managed runtime operation is bound under.
const PREFIX: &str = "/2026-10-01/runtimes";

/// The account every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`), spelled out here
/// so a wrong account in the implementation fails.
const ACCOUNT: &str = "000000000000";

/// The runtime ARN the service must build for `name`: the resource part of a runtime's ARN
/// is `runtime/<RuntimeName>`, so `Arn` and `Name` of one answer always name the same
/// resource and a client can build either from the other.
fn runtime_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:runtime/{name}")
}

/// The ARN of version `version` of the runtime `name`, which `RuntimeArn` writes as the
/// runtime's own ARN followed by `/version/<name>`.
fn version_arn(name: &str, version: &str) -> String {
    format!("{}/version/{version}", runtime_arn(name))
}

/// The same for an alias.
fn alias_arn(name: &str, alias: &str) -> String {
    format!("{}/alias/{alias}", runtime_arn(name))
}

/// The `Message` a `ResourceNotFoundException` of this tree carries for a RUNTIME this
/// account does not hold, from an operation that words the refusal no other way: one fixed
/// sentence naming the kind of resource addressed, with no part of the request in it.
pub(crate) const RUNTIME_ABSENT: &str = "Runtime does not exist";

/// The same for a runtime VERSION its runtime does not hold.
pub(crate) const VERSION_ABSENT: &str = "Runtime version does not exist";

/// The same for a runtime ALIAS.
pub(crate) const ALIAS_ABSENT: &str = "Runtime alias does not exist";

/// What `CreateRuntimeAlias` states instead when the runtime it would hang the alias off is
/// not there: this operation's own sentence, down to the exclamation mark.
pub(crate) const CREATE_ALIAS_RUNTIME_ABSENT: &str = "Runtime does not exist!";

/// What `CreateRuntimeVersion` states instead: one sentence naming the call and both
/// conditions that stop it.
pub(crate) const CREATE_VERSION_RUNTIME_UNUSABLE: &str =
    "Could not create version! Runtime does not exist or is not active.";

/// What `DeleteRuntimeVersion` states instead, for either half of the pair it resolves.
pub(crate) const DELETE_VERSION_ABSENT: &str = "Runtime version not found";

/// What `RestoreRuntime` states instead when the `RuntimeAlias` that scopes it names no
/// alias of the runtime.
pub(crate) const RESTORE_ALIAS_ABSENT: &str = "Alias does not exist";

/// The `Message` a `ResourceConflictException` of this tree carries for a `Name` already
/// held: one fixed sentence naming the kind of resource the create asked for, with no part
/// of the request in it — not the colliding name, not an ARN and not the scope the name is
/// unique in.
pub(crate) const RUNTIME_TAKEN: &str = "Runtime already exists";

/// The same for a runtime VERSION name its runtime already holds.
pub(crate) const VERSION_TAKEN: &str = "Runtime version already exists";

/// The same for a runtime ALIAS name its runtime already holds.
pub(crate) const ALIAS_TAKEN: &str = "Runtime alias already exists";

/// `value` as a client puts it in a non-greedy `@httpLabel`: the reserved characters an ARN
/// carries percent-encoded, which is what an SDK sends for a label of this shape.
fn label(value: &str) -> String {
    value.replace(':', "%3A").replace('/', "%2F")
}

/// [`call`] carrying request headers — the recovery window every `Delete…` binds to
/// `x-amzn-runtime-recovery-window-in-days`, which the sibling harness has no connector
/// operation to carry.
async fn call_with(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    headers: &[(&str, String)],
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    for (name, value) in headers {
        builder = builder.header(*name, value.as_str());
    }
    let request = builder
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The sentence a refusal carries, whichever casing its modelled member uses: the parameter
/// and conflict classes of this model declare `message`, the not-found class `Message`.
fn refusal_message(answer: &Answer) -> String {
    let lower = text(&answer.body, "/message");
    if lower.is_empty() {
        text(&answer.body, "/Message")
    } else {
        lower
    }
}

/// Assert `answer` is the modelled refusal `code` with status `status`, carrying exactly
/// `message`.
fn assert_refusal(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answer.status, answer.body
    );
    let actual = text(&answer.body, "/__type");
    assert!(
        actual.ends_with(code),
        "case {case:?}: expected {code}, got {actual:?} with {:?}",
        answer.body
    );
    assert_eq!(
        refusal_message(answer),
        message,
        "case {case:?}: expected the refusal to state {message:?}, got {:?}",
        answer.body
    );
}

/// `CreateRuntime` for `name`, with `extra` merged into the request body.
async fn create_runtime(router: &MultiServiceRouter, name: &str, extra: Value) -> Answer {
    let mut request = json!({ "Name": name });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    call(router, "POST", PREFIX, Some(request)).await
}

/// Create the runtime `name` and fail the test if it was not created.
async fn runtime(router: &MultiServiceRouter, name: &str) {
    let created = create_runtime(router, name, json!({})).await;
    assert_eq!(
        created.status, 202,
        "setup: CreateRuntime({name:?}) must succeed, got {} with {:?}",
        created.status, created.body
    );
}

/// `CreateRuntimeVersion` for `version` of `name`, referencing `image`.
async fn create_version(
    router: &MultiServiceRouter,
    name: &str,
    version: &str,
    image: &str,
    extra: Value,
) -> Answer {
    let mut request = json!({ "Name": version, "ImageUri": image });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    call(
        router,
        "POST",
        &format!("{PREFIX}/{name}/versions"),
        Some(request),
    )
    .await
}

/// `CreateRuntimeAlias` for `alias` of `name`, pointing at `version`.
async fn create_alias(
    router: &MultiServiceRouter,
    name: &str,
    alias: &str,
    version: &str,
    extra: Value,
) -> Answer {
    let mut request = json!({ "Name": alias, "RuntimeVersion": version });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    call(
        router,
        "POST",
        &format!("{PREFIX}/{name}/aliases"),
        Some(request),
    )
    .await
}

/// The runtime version `version` of `name` once its creation has finished: a create leaves
/// it `CREATING`, "being created", and the clock owes it `ACTIVE`. Waits for the CONDITION,
/// never for a span of the wall clock.
async fn active_version(router: &MultiServiceRouter, name: &str, version: &str) -> Answer {
    let uri = format!("{PREFIX}/{name}/versions/{version}");
    poll_until(
        &format!("the runtime version {version:?} of {name:?} reaches ACTIVE"),
        || call(router, "GET", &uri, None),
        |answer| answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
    )
    .await
}

/// The same for an alias, which a create leaves `CREATING` and an update that moves it
/// leaves `UPDATING`.
async fn active_alias(router: &MultiServiceRouter, name: &str, alias: &str) -> Answer {
    let uri = format!("{PREFIX}/{name}/aliases/{alias}");
    poll_until(
        &format!("the runtime alias {alias:?} of {name:?} reaches ACTIVE"),
        || call(router, "GET", &uri, None),
        |answer| answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
    )
    .await
}

/// The `Name`s a listing reported, in the order it reported them.
fn listed_names(what: &str, answer: &Answer) -> Vec<String> {
    answer.body["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("{what} must return an Items list: {:?}", answer.body))
        .iter()
        .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: a create stores what the request asked for and every read of the tree reports that
/// record, under the ARN the service builds for it.
///
/// The rows vary what the rule generalises over: a runtime carrying every optional member
/// and one carrying none, versions referencing two different forms of image reference, an
/// alias with and without a description — each read back through its own `Get…` and through
/// the listing that reports it.
#[tokio::test]
async fn every_answer_about_the_runtime_tree_is_read_off_the_stored_record() {
    let router = emulator();

    let rows = [
        (
            "every optional member given",
            "python3.14",
            json!({
                "Description": "the house runtime",
                "LicenseInfo": "Apache-2.0",
                "Tags": { "team": "core" },
                "ReleaseLifecycle": { "ReleaseState": "GA", "DeprecationDate": "2099-01-01" },
            }),
        ),
        ("no optional member at all", "bare.runtime-1", json!({})),
    ];

    for (case, name, extra) in &rows {
        let created = create_runtime(&router, name, extra.clone()).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateRuntime, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            text(&created.body, "/Arn"),
            runtime_arn(name),
            "case {case:?}: the Arn names the runtime of this account and Region, got {:?}",
            created.body
        );

        let read = call(&router, "GET", &format!("{PREFIX}/{name}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetRuntime, got {} with {:?}",
            read.status, read.body
        );
        for member in ["Arn", "Name", "Description", "LicenseInfo", "ReleaseLifecycle"] {
            assert_eq!(
                at(&read.body, &format!("/{member}")),
                at(&created.body, &format!("/{member}")),
                "case {case:?}: GetRuntime must report the {member} the create stored, got {:?}",
                read.body
            );
        }
        assert_eq!(
            text(&read.body, "/State"),
            "ACTIVE",
            "case {case:?}: a created runtime is active and available for use, got {:?}",
            read.body
        );
        assert_eq!(
            at(&read.body, "/PendingDeletionAt"),
            Value::Null,
            "case {case:?}: PendingDeletionAt is present only when State is PENDING_DELETION, \
             got {:?}",
            read.body
        );
        assert!(
            names_an_opaque_runtime_id(&text(&read.body, "/Id")),
            "case {case:?}: GetRuntime reports the Id the service assigned, got {:?}",
            read.body
        );
        assert_eq!(
            text(&read.body, "/Created"),
            text(&created.body, "/Created"),
            "case {case:?}: Created is the instant the create recorded, got {:?}",
            read.body
        );
    }

    let listed = call(&router, "GET", PREFIX, None).await;
    assert_eq!(
        listed_names("ListRuntimes", &listed),
        vec!["bare.runtime-1".to_string(), "python3.14".to_string()],
        "ListRuntimes reports every runtime of the account, got {:?}",
        listed.body
    );

    let versions = [
        (
            "a tag reference",
            "v1",
            "123456789012.dkr.ecr.eu-west-1.amazonaws.com/runtimes:v1",
        ),
        (
            "a digest reference",
            "v2_0",
            "123456789012.dkr.ecr.eu-west-1.amazonaws.com/runtimes@sha256:0123456789abcdef",
        ),
    ];
    for (case, version, image) in &versions {
        let created = create_version(&router, "python3.14", version, image, json!({})).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 from CreateRuntimeVersion, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            text(&created.body, "/Arn"),
            version_arn("python3.14", version),
            "case {case:?}: a version's Arn is its runtime's followed by /version/<Name>, got \
             {:?}",
            created.body
        );
        assert_eq!(
            text(&created.body, "/ResolvedUri"),
            *image,
            "case {case:?}: the version resolves to the image the create referenced, got {:?}",
            created.body
        );
        assert_eq!(
            text(&created.body, "/State"),
            "CREATING",
            "case {case:?}: a runtime version starts being created, got {:?}",
            created.body
        );

        let settled = active_version(&router, "python3.14", version).await;
        assert_eq!(
            text(&settled.body, "/ResolvedUri"),
            *image,
            "case {case:?}: GetRuntimeVersion reports the image the create stored, got {:?}",
            settled.body
        );
        assert_eq!(
            text(&settled.body, "/Created"),
            text(&created.body, "/Created"),
            "case {case:?}: Created is the instant the create recorded, got {:?}",
            settled.body
        );
    }

    let listed = call(&router, "GET", &format!("{PREFIX}/python3.14/versions"), None).await;
    assert_eq!(
        listed_names("ListRuntimeVersions", &listed),
        vec!["v1".to_string(), "v2_0".to_string()],
        "ListRuntimeVersions reports every version of the runtime, got {:?}",
        listed.body
    );

    let aliases = [
        (
            "with a description",
            "current",
            "v1",
            json!({ "Description": "what functions use" }),
        ),
        ("with none", "next", "v2_0", json!({})),
    ];
    for (case, alias, version, extra) in &aliases {
        let created = create_alias(&router, "python3.14", alias, version, extra.clone()).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 from CreateRuntimeAlias, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            text(&created.body, "/Arn"),
            alias_arn("python3.14", alias),
            "case {case:?}: an alias's Arn is its runtime's followed by /alias/<Name>, got {:?}",
            created.body
        );
        assert_eq!(
            text(&created.body, "/RuntimeVersionArn"),
            version_arn("python3.14", version),
            "case {case:?}: the alias names the ARN of the version it points at, got {:?}",
            created.body
        );
        assert_eq!(
            text(&created.body, "/State"),
            "CREATING",
            "case {case:?}: a runtime alias starts being created, got {:?}",
            created.body
        );

        let settled = active_alias(&router, "python3.14", alias).await;
        assert_eq!(
            at(&settled.body, "/Description"),
            at(&created.body, "/Description"),
            "case {case:?}: GetRuntimeAlias reports the description the create stored, got {:?}",
            settled.body
        );
        assert_eq!(
            text(&settled.body, "/RuntimeVersion"),
            *version,
            "case {case:?}: the alias still points at the version it was created for, got {:?}",
            settled.body
        );
    }

    let listed = call(&router, "GET", &format!("{PREFIX}/python3.14/aliases"), None).await;
    assert_eq!(
        listed_names("ListRuntimeAliases", &listed),
        vec!["current".to_string(), "next".to_string()],
        "ListRuntimeAliases reports every alias of the runtime, got {:?}",
        listed.body
    );

    // One runtime's children are its own: the second runtime, which nothing was created
    // under, reports none.
    let empty = call(
        &router,
        "GET",
        &format!("{PREFIX}/bare.runtime-1/versions"),
        None,
    )
    .await;
    assert_eq!(
        at(&empty.body, "/Items"),
        json!([]),
        "a runtime nothing was created under reports no versions, got {:?}",
        empty.body
    );
}

/// RULE: a `RuntimeIdentifier` is "either the runtime name or the fully qualified runtime
/// ARN", and both address the same runtime; an ARN of another account addresses a resource
/// the caller may not reach.
#[tokio::test]
async fn a_runtime_is_addressed_by_its_name_or_by_its_arn() {
    let router = emulator();
    runtime(&router, "addressable").await;

    for (case, identifier) in [
        ("the bare name", "addressable".to_string()),
        ("this account's ARN", label(&runtime_arn("addressable"))),
    ] {
        let read = call(&router, "GET", &format!("{PREFIX}/{identifier}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetRuntime, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            text(&read.body, "/Arn"),
            runtime_arn("addressable"),
            "case {case:?}: both identifier forms address the one runtime, got {:?}",
            read.body
        );
    }

    let theirs = label(&format!(
        "arn:aws:lambda:{REGION}:111122223333:runtime/addressable"
    ));
    let refused = call(&router, "GET", &format!("{PREFIX}/{theirs}"), None).await;
    assert_eq!(
        refused.status, 403,
        "an ARN of another account is an authorization refusal, got {} with {:?}",
        refused.status, refused.body
    );
}

/// RULE: a resource the request names and this account does not hold is reported
/// `ResourceNotFoundException` (404) with the sentence THE OPERATION THAT REFUSED words for
/// it — the text belongs to the operation and to the branch of it that could not resolve its
/// target, not to the kind of resource alone, so four of these operations state their own
/// sentence and the rest state this tree's shared one. Whichever sentence it is, it is FIXED
/// text and carries nothing of the request: not the identifier supplied, and not an ARN
/// built from it.
///
/// The rows are every runtime-scoped operation that can refuse this way, each paired with
/// the resource of the tree whose absence it is answering — so an operation whose wording is
/// its own and one that shares the tree's sentence are asserted side by side, and
/// `DeleteRuntimeVersion` is asked with each half of the pair it resolves missing.
#[tokio::test]
async fn a_resource_this_account_does_not_hold_is_named_as_the_refusing_operation_words_it() {
    let router = emulator();
    runtime(&router, "held").await;
    assert_eq!(
        create_version(&router, "held", "v1", "registry/image:v1", json!({}))
            .await
            .status,
        201,
        "setup: the version must be created"
    );

    let rows = [
        (
            "GetRuntime on a runtime this account does not hold",
            "GET",
            format!("{PREFIX}/absent.runtime"),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "UpdateRuntime on a runtime this account does not hold",
            "PUT",
            format!("{PREFIX}/absent.runtime"),
            Some(json!({ "Description": "nothing to update" })),
            RUNTIME_ABSENT,
        ),
        (
            "DeleteRuntime on a runtime this account does not hold",
            "DELETE",
            format!("{PREFIX}/absent.runtime"),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "GetRuntime on a runtime this account does not hold, addressed by its ARN",
            "GET",
            format!("{PREFIX}/{}", label(&runtime_arn("absent.runtime"))),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "ListRuntimeAliases over a runtime that is not there",
            "GET",
            format!("{PREFIX}/absent.runtime/aliases"),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "ListRuntimeVersions over a runtime that is not there",
            "GET",
            format!("{PREFIX}/absent.runtime/versions"),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "GetRuntimeVersion under a runtime that is not there either",
            "GET",
            format!("{PREFIX}/absent.runtime/versions/v1"),
            None,
            RUNTIME_ABSENT,
        ),
        (
            "GetRuntimeVersion on a version its runtime does not hold",
            "GET",
            format!("{PREFIX}/held/versions/absent"),
            None,
            VERSION_ABSENT,
        ),
        (
            "UpdateRuntimeVersion on a version its runtime does not hold",
            "PATCH",
            format!("{PREFIX}/held/versions/absent"),
            Some(json!({ "ReleaseNotes": "nothing to update" })),
            VERSION_ABSENT,
        ),
        (
            "GetRuntimeAlias on an alias its runtime does not hold",
            "GET",
            format!("{PREFIX}/held/aliases/absent"),
            None,
            ALIAS_ABSENT,
        ),
        (
            "DeleteRuntimeAlias on an alias its runtime does not hold",
            "DELETE",
            format!("{PREFIX}/held/aliases/absent"),
            None,
            ALIAS_ABSENT,
        ),
        (
            "UpdateRuntimeAlias on an alias its runtime does not hold",
            "PUT",
            format!("{PREFIX}/held/aliases/absent"),
            Some(json!({ "RuntimeVersion": "v1" })),
            ALIAS_ABSENT,
        ),
        (
            "CreateRuntimeAlias under a runtime this account does not hold",
            "POST",
            format!("{PREFIX}/absent.runtime/aliases"),
            Some(json!({ "Name": "current", "RuntimeVersion": "v1" })),
            CREATE_ALIAS_RUNTIME_ABSENT,
        ),
        (
            "CreateRuntimeAlias pointing at a version its runtime does not hold",
            "POST",
            format!("{PREFIX}/held/aliases"),
            Some(json!({ "Name": "dangling", "RuntimeVersion": "absent" })),
            VERSION_ABSENT,
        ),
        (
            "CreateRuntimeVersion under a runtime this account does not hold",
            "POST",
            format!("{PREFIX}/absent.runtime/versions"),
            Some(json!({ "Name": "v1", "ImageUri": "registry/image:v1" })),
            CREATE_VERSION_RUNTIME_UNUSABLE,
        ),
        (
            "DeleteRuntimeVersion on a version its runtime does not hold",
            "DELETE",
            format!("{PREFIX}/held/versions/absent"),
            None,
            DELETE_VERSION_ABSENT,
        ),
        (
            "DeleteRuntimeVersion under a runtime that is not there either",
            "DELETE",
            format!("{PREFIX}/absent.runtime/versions/v1"),
            None,
            DELETE_VERSION_ABSENT,
        ),
        (
            "RestoreRuntime scoped to an alias its runtime does not hold",
            "POST",
            format!("{PREFIX}/held/restore?RuntimeAlias=absent"),
            None,
            RESTORE_ALIAS_ABSENT,
        ),
        (
            "RestoreRuntime scoped to a version its runtime does not hold",
            "POST",
            format!("{PREFIX}/held/restore?RuntimeVersion=absent"),
            None,
            VERSION_ABSENT,
        ),
        (
            "RestoreRuntime on a runtime this account does not hold",
            "POST",
            format!("{PREFIX}/absent.runtime/restore"),
            None,
            RUNTIME_ABSENT,
        ),
    ];
    for (case, method, uri, body, message) in &rows {
        let refused = call(&router, method, uri, body.clone()).await;
        assert_refusal(case, &refused, 404, "ResourceNotFoundException", message);
        let stated = text(&refused.body, "/Message");
        for leaked in ["absent", "arn:", "runtime/", "held", "v1"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?}: the refusal states FIXED text, with nothing of the request in \
                 it ({leaked:?}), got {stated:?}"
            );
        }
    }
}

/// RULE: each `Delete…` SCHEDULES its resource — it enters `PENDING_DELETION`, reports the
/// instant the deletion will execute, and `RestoreRuntime` returns it to `ACTIVE` until
/// then; restoring a resource that is already `ACTIVE` is a no-op success, and repeating a
/// delete succeeds without moving the schedule the first one set.
///
/// The rows are the three resources of the tree, each with its own recovery window: the
/// shortest the parameter admits, the longest, and the default when the request names none.
#[tokio::test]
async fn a_scheduled_deletion_is_restorable_until_it_executes() {
    let router = emulator();
    runtime(&router, "scheduled").await;
    assert_eq!(
        create_version(&router, "scheduled", "v1", "registry/image:v1", json!({}))
            .await
            .status,
        201,
        "setup: the version must be created"
    );
    active_version(&router, "scheduled", "v1").await;
    assert_eq!(
        create_alias(&router, "scheduled", "live", "v1", json!({}))
            .await
            .status,
        201,
        "setup: the alias must be created"
    );
    active_alias(&router, "scheduled", "live").await;
    // The runtime row needs a runtime of its own: a runtime that still parents a live child
    // cannot be scheduled at all, which is the rule the state-gate case below pins.
    runtime(&router, "scheduled.alone").await;

    let rows = [
        (
            "the alias",
            "scheduled",
            format!("{PREFIX}/scheduled/aliases/live"),
            Some("7"),
            "?RuntimeAlias=live",
        ),
        (
            "the version",
            "scheduled",
            format!("{PREFIX}/scheduled/versions/v1"),
            Some("30"),
            "?RuntimeVersion=v1",
        ),
        (
            "the runtime itself",
            "scheduled.alone",
            format!("{PREFIX}/scheduled.alone"),
            None,
            "",
        ),
    ];

    for (case, owner, uri, window, scope) in &rows {
        let headers: Vec<(&str, String)> = window
            .map(|days| vec![("x-amzn-runtime-recovery-window-in-days", days.to_string())])
            .unwrap_or_default();
        let scheduled = call_with(&router, "DELETE", uri, &headers).await;
        assert_eq!(
            scheduled.status, 202,
            "case {case:?}: expected HTTP 202 from the delete, got {} with {:?}",
            scheduled.status, scheduled.body
        );

        let read = call(&router, "GET", uri, None).await;
        assert_eq!(
            text(&read.body, "/State"),
            "PENDING_DELETION",
            "case {case:?}: a scheduled resource is PENDING_DELETION, got {:?}",
            read.body
        );
        let pending_at = text(&read.body, "/PendingDeletionAt");
        assert!(
            !pending_at.is_empty(),
            "case {case:?}: a scheduled resource reports when it will be deleted, got {:?}",
            read.body
        );

        // The schedule is the first delete's: repeating it succeeds and moves nothing.
        let repeated = call_with(&router, "DELETE", uri, &headers).await;
        assert_eq!(
            repeated.status, 202,
            "case {case:?}: a repeated delete succeeds, got {} with {:?}",
            repeated.status, repeated.body
        );
        let reread = call(&router, "GET", uri, None).await;
        assert_eq!(
            text(&reread.body, "/PendingDeletionAt"),
            pending_at,
            "case {case:?}: a repeated delete leaves the schedule the first one set, got {:?}",
            reread.body
        );

        let restore = format!("{PREFIX}/{owner}/restore{scope}");
        let restored = call(&router, "POST", &restore, None).await;
        assert_eq!(
            restored.status, 200,
            "case {case:?}: expected HTTP 200 from RestoreRuntime, got {} with {:?}",
            restored.status, restored.body
        );
        assert_eq!(
            text(&restored.body, "/State"),
            "ACTIVE",
            "case {case:?}: a restore returns the resource to the ACTIVE state, got {:?}",
            restored.body
        );

        let read = call(&router, "GET", uri, None).await;
        assert_eq!(
            text(&read.body, "/State"),
            "ACTIVE",
            "case {case:?}: the restored resource stays active, got {:?}",
            read.body
        );
        assert_eq!(
            at(&read.body, "/PendingDeletionAt"),
            Value::Null,
            "case {case:?}: a restored resource reports no scheduled deletion, got {:?}",
            read.body
        );

        let again = call(&router, "POST", &restore, None).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: restoring a resource that is already ACTIVE is a no-op success, \
             got {} with {:?}",
            again.status, again.body
        );
        assert_eq!(
            text(&again.body, "/LastModified"),
            text(&restored.body, "/LastModified"),
            "case {case:?}: a no-op restore changes nothing, not even LastModified, got {:?}",
            again.body
        );
    }

    // The two scope parameters are mutually exclusive.
    let ambiguous = call(
        &router,
        "POST",
        &format!("{PREFIX}/scheduled/restore?RuntimeVersion=v1&RuntimeAlias=live"),
        None,
    )
    .await;
    assert_refusal(
        "both scope parameters",
        &ambiguous,
        400,
        "InvalidParameterValueException",
        "RuntimeVersion and RuntimeAlias are mutually exclusive: specify at most one",
    );
}

/// RULE over the runtime tree, with exactly ONE look per transition: the asynchronous half of a
/// create or an update is still in flight to the call that FOLLOWS it, so that call's own answer
/// carries the transient state the model documents (`CREATING`, "being created"; `UPDATING` for
/// an alias "being updated to point to a new runtime version"), the read taken straight after it
/// reports that same transient, and the read taken once it falls due reports `ACTIVE` — the same
/// rule the sibling connector suite ([`crate::lifecycle_convergence`]) pins for a connector's
/// provisioning.
///
/// The rows span which resource the transition belongs to (a version, an alias) and which
/// call started it (a create, the update that moves an alias). Nothing here waits out a span,
/// and no look is decided by how fast the host got it in: a record keeps its transient until a
/// call settles it, so BOTH halves move the due instant the records carry
/// ([`owed_changes_fall_due_at`]) — held open for the look that has to find the work still in
/// flight, reached for the one taken after it.
#[tokio::test]
async fn the_read_after_a_create_or_an_update_reports_it_in_flight_then_the_reached_state() {
    let (router, engine) = emulator_with_engine();
    runtime(&router, "settling").await;

    for (case, version, image) in [
        ("the first version", "v1", "registry/image:v1"),
        ("a second version", "v2_0", "registry/image:v2"),
    ] {
        let created = create_version(&router, "settling", version, image, json!({})).await;
        assert_eq!(
            text(&created.body, "/State"),
            "CREATING",
            "case {case:?}: the create that starts the work carries the transient state \
             itself, got {:?}",
            created.body
        );
        owed_changes_fall_due_at(&engine, "settling", case, SystemTime::now() + NOT_YET_DUE);
        let read = call(
            &router,
            "GET",
            &format!("{PREFIX}/settling/versions/{version}"),
            None,
        )
        .await;
        assert_eq!(
            text(&read.body, "/State"),
            "CREATING",
            "case {case:?}: one read after the create must still report the creation the clock \
             owes, got {:?}",
            read.body
        );
        owed_changes_fall_due_at(&engine, "settling", case, SystemTime::now() - NOT_YET_DUE);
        let settled = call(
            &router,
            "GET",
            &format!("{PREFIX}/settling/versions/{version}"),
            None,
        )
        .await;
        assert_eq!(
            text(&settled.body, "/State"),
            "ACTIVE",
            "case {case:?}: one read once the creation falls due must report the state it \
             reached, got {:?}",
            settled.body
        );
    }

    let created = create_alias(&router, "settling", "live", "v1", json!({})).await;
    assert_eq!(
        text(&created.body, "/State"),
        "CREATING",
        "an alias's create carries the transient state itself, got {:?}",
        created.body
    );
    owed_changes_fall_due_at(
        &engine,
        "settling",
        "an alias being created",
        SystemTime::now() + NOT_YET_DUE,
    );
    let read = call(&router, "GET", &format!("{PREFIX}/settling/aliases/live"), None).await;
    assert_eq!(
        text(&read.body, "/State"),
        "CREATING",
        "one read after the create must still report the creation the clock owes, got {:?}",
        read.body
    );
    owed_changes_fall_due_at(
        &engine,
        "settling",
        "an alias being created",
        SystemTime::now() - NOT_YET_DUE,
    );
    let read = call(&router, "GET", &format!("{PREFIX}/settling/aliases/live"), None).await;
    assert_eq!(
        text(&read.body, "/State"),
        "ACTIVE",
        "one read once the creation falls due must report the state the alias reached, got {:?}",
        read.body
    );

    let moved = call(
        &router,
        "PUT",
        &format!("{PREFIX}/settling/aliases/live"),
        Some(json!({ "RuntimeVersion": "v2_0" })),
    )
    .await;
    assert_eq!(
        text(&moved.body, "/State"),
        "UPDATING",
        "the update that moves an alias carries the transient state itself, got {:?}",
        moved.body
    );
    owed_changes_fall_due_at(
        &engine,
        "settling",
        "an alias being moved",
        SystemTime::now() + NOT_YET_DUE,
    );
    let after_move = call(&router, "GET", &format!("{PREFIX}/settling/aliases/live"), None).await;
    assert_eq!(
        text(&after_move.body, "/State"),
        "UPDATING",
        "one read after the move must still report the update the clock owes, got {:?}",
        after_move.body
    );
    owed_changes_fall_due_at(
        &engine,
        "settling",
        "an alias being moved",
        SystemTime::now() - NOT_YET_DUE,
    );
    let after_move = call(&router, "GET", &format!("{PREFIX}/settling/aliases/live"), None).await;
    assert_eq!(
        text(&after_move.body, "/State"),
        "ACTIVE",
        "one read once the move falls due must report the state the update reached, got {:?}",
        after_move.body
    );
    assert_eq!(
        text(&after_move.body, "/RuntimeVersion"),
        "v2_0",
        "the moved alias points at the version the update named, got {:?}",
        after_move.body
    );
}

/// RULE: a resource's state decides which calls it permits — "runtime versions and aliases
/// must be deleted or scheduled for deletion before deleting the runtime", a runtime version
/// "must be in the ACTIVE state" to be updated, a resource scheduled for deletion cannot be
/// modified or given new children, and a restore "only works while the target is
/// PENDING_DELETION".
#[tokio::test]
async fn a_state_that_does_not_permit_the_call_refuses_it() {
    let (router, engine) = emulator_with_engine();
    runtime(&router, "gated").await;
    assert_eq!(
        create_version(&router, "gated", "v1", "registry/image:v1", json!({}))
            .await
            .status,
        201,
        "setup: the version must be created"
    );

    // A version the clock still owes its creation is not in the ACTIVE state the update
    // requires, and is in no state to be restored either. The creation is owed from the call
    // that started it, so the case holds the instant it falls due open.
    owed_changes_fall_due_at(
        &engine,
        "gated",
        "a version still being created",
        SystemTime::now() + NOT_YET_DUE,
    );
    let too_early = call(
        &router,
        "PATCH",
        &format!("{PREFIX}/gated/versions/v1"),
        Some(json!({ "ReleaseNotes": "too early" })),
    )
    .await;
    assert_refusal(
        "an update of a version still being created",
        &too_early,
        409,
        "ResourceConflictException",
        "Runtime version v1 is in state Creating and cannot be updated. Only ACTIVE runtime \
         versions can be updated.",
    );
    let not_scheduled = call(
        &router,
        "POST",
        &format!("{PREFIX}/gated/restore?RuntimeVersion=v1"),
        None,
    )
    .await;
    assert_refusal(
        "a restore of a version that is not scheduled for deletion",
        &not_scheduled,
        409,
        "ResourceConflictException",
        "Runtime version v1 is in state Creating and cannot be restored. Only PENDING_DELETION \
         runtime versions can be restored.",
    );

    // Let the clock reach what it owes the tree again: from here the cases are about the
    // states a call puts a resource in, not about one the clock still owes.
    owed_changes_fall_due_at(
        &engine,
        "gated",
        "the creation of the version",
        SystemTime::now() - NOT_YET_DUE,
    );
    active_version(&router, "gated", "v1").await;

    // The runtime still parents a live version.
    let blocked = call(&router, "DELETE", &format!("{PREFIX}/gated"), None).await;
    assert_refusal(
        "a runtime whose version is still live",
        &blocked,
        409,
        "ResourceConflictException",
        "Runtime gated cannot be deleted. Runtime versions and aliases must be deleted or \
         scheduled for deletion before deleting the runtime.",
    );

    // Once the version is scheduled, the runtime's own delete is accepted.
    assert_eq!(
        call(&router, "DELETE", &format!("{PREFIX}/gated/versions/v1"), None)
            .await
            .status,
        202,
        "setup: the version must be scheduled for deletion"
    );
    let accepted = call(&router, "DELETE", &format!("{PREFIX}/gated"), None).await;
    assert_eq!(
        accepted.status, 202,
        "a runtime whose children are all released is scheduled, got {} with {:?}",
        accepted.status, accepted.body
    );

    // A released runtime permits neither an update nor a new child.
    let refused = call(
        &router,
        "PUT",
        &format!("{PREFIX}/gated"),
        Some(json!({ "Description": "no" })),
    )
    .await;
    assert_refusal(
        "an update of a runtime scheduled for deletion",
        &refused,
        409,
        "ResourceConflictException",
        "Runtime gated is in state PendingDeletion and cannot be updated. Only ACTIVE runtimes \
         can be updated.",
    );
    let refused = create_version(&router, "gated", "v2", "registry/image:v2", json!({})).await;
    assert_refusal(
        "a new version under a runtime scheduled for deletion",
        &refused,
        409,
        "ResourceConflictException",
        "Runtime gated is in state PendingDeletion and cannot be given new runtime versions. \
         Only ACTIVE runtimes can be given new runtime versions.",
    );
    let refused = create_alias(&router, "gated", "any", "v1", json!({})).await;
    assert_refusal(
        "a new alias under a runtime scheduled for deletion",
        &refused,
        409,
        "ResourceConflictException",
        "Runtime gated is in state PendingDeletion and cannot be given new runtime aliases. \
         Only ACTIVE runtimes can be given new runtime aliases.",
    );
}

/// RULE: `RuntimeReleaseLifecycle$ReleaseState` — "`DEPRECATED` requires a `DeprecationDate`
/// on or before today (UTC); `PREVIEW` and `GA` require a later one, or none. Reads report
/// `DEPRECATED` once `DeprecationDate` is reached."
///
/// The rows span every release state the model declares
/// (`smithy_query(query="shape",shape="RuntimeReleaseState")` -> `PREVIEW | GA |
/// DEPRECATED`), against a date already past and a later one; the read half of the rule is
/// asserted on both sides of that boundary.
#[tokio::test]
async fn a_release_lifecycle_is_refused_against_the_deprecation_date_it_needs() {
    let router = emulator();

    let rows = [
        ("deprecated with a past date", "DEPRECATED", "2020-01-01", true),
        ("deprecated with a later date", "DEPRECATED", "2099-01-01", false),
        ("generally available, a later date", "GA", "2099-01-01", true),
        ("generally available, a past date", "GA", "2020-01-01", false),
        ("in preview, a later date", "PREVIEW", "2099-01-01", true),
        ("in preview, a past date", "PREVIEW", "2020-01-01", false),
    ];
    for (index, (case, release_state, date, accepted)) in rows.iter().enumerate() {
        let name = format!("lifecycle-{index}");
        // The refusal states today's UTC date, which the service reads off its own clock.
        // Taken on both sides of the call, so a case that straddles midnight still names a
        // date the call could have been answered on rather than failing on the crossing.
        let before = runtime_state::today(SystemTime::now());
        let created = create_runtime(
            &router,
            &name,
            json!({
                "ReleaseLifecycle": { "ReleaseState": release_state, "DeprecationDate": date }
            }),
        )
        .await;
        let after = runtime_state::today(SystemTime::now());
        if *accepted {
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected the create to be accepted, got {} with {:?}",
                created.status, created.body
            );
        } else {
            let requirement = |today: &str| {
                if *release_state == "DEPRECATED" {
                    format!(
                        "ReleaseState 'DEPRECATED' requires a DeprecationDate on or before \
                         today ({today}). Supply one, or declare PREVIEW or GA."
                    )
                } else {
                    format!(
                        "ReleaseState '{release_state}' is inconsistent with DeprecationDate \
                         '{date}', which is on or before today ({today}). Declare DEPRECATED, \
                         or supply a later DeprecationDate."
                    )
                }
            };
            let stated = text(&created.body, "/message");
            assert!(
                stated == requirement(&before) || stated == requirement(&after),
                "case {case:?}: expected the refusal {:?}, got {stated:?}",
                requirement(&after)
            );
            assert_eq!(
                created.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {:?}",
                created.status, created.body
            );
        }
    }

    // The read half, on both sides of the boundary.
    let read = call(&router, "GET", &format!("{PREFIX}/lifecycle-0"), None).await;
    assert_eq!(
        text(&read.body, "/ReleaseLifecycle/ReleaseState"),
        "DEPRECATED",
        "a lifecycle whose DeprecationDate is reached reports DEPRECATED, got {:?}",
        read.body
    );
    let read = call(&router, "GET", &format!("{PREFIX}/lifecycle-2"), None).await;
    assert_eq!(
        text(&read.body, "/ReleaseLifecycle/ReleaseState"),
        "GA",
        "a lifecycle whose DeprecationDate is not reached reports the state it stores, got {:?}",
        read.body
    );

    // An update replaces the members in force, and "omitting or providing an empty object
    // removes the existing lifecycle".
    let updated = call(
        &router,
        "PUT",
        &format!("{PREFIX}/lifecycle-2"),
        Some(json!({ "LicenseInfo": "MIT" })),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "an update with no lifecycle must be served, got {} with {:?}",
        updated.status, updated.body
    );
    let read = call(&router, "GET", &format!("{PREFIX}/lifecycle-2"), None).await;
    assert_eq!(
        at(&read.body, "/ReleaseLifecycle"),
        Value::Null,
        "omitting the lifecycle removes the existing one, got {:?}",
        read.body
    );
    assert_eq!(
        text(&read.body, "/LicenseInfo"),
        "MIT",
        "the update stores what it carried, got {:?}",
        read.body
    );
    assert_eq!(
        at(&read.body, "/Description"),
        Value::Null,
        "a member the update omitted is cleared, got {:?}",
        read.body
    );
}

/// RULE: a runtime version is immutable but for its release notes, and an alias is "a named
/// pointer to a runtime version" that an update moves to another version of the same
/// runtime.
#[tokio::test]
async fn a_version_changes_only_its_notes_and_an_alias_moves_between_versions() {
    let router = emulator();
    runtime(&router, "mutable").await;
    for version in ["v1", "v2"] {
        assert_eq!(
            create_version(
                &router,
                "mutable",
                version,
                &format!("registry/image:{version}"),
                json!({ "ReleaseNotes": "first cut" }),
            )
            .await
            .status,
            201,
            "setup: the version {version} must be created"
        );
    }
    active_version(&router, "mutable", "v1").await;
    active_version(&router, "mutable", "v2").await;

    let updated = call(
        &router,
        "PATCH",
        &format!("{PREFIX}/mutable/versions/v1"),
        Some(json!({ "ReleaseNotes": "second cut" })),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "UpdateRuntimeVersion must be served, got {} with {:?}",
        updated.status, updated.body
    );
    assert_eq!(
        text(&updated.body, "/ReleaseNotes"),
        "second cut",
        "the update stores the notes it carried, got {:?}",
        updated.body
    );
    assert_eq!(
        text(&updated.body, "/ResolvedUri"),
        "registry/image:v1",
        "a runtime version is immutable: the image it references is untouched, got {:?}",
        updated.body
    );
    let read = call(&router, "GET", &format!("{PREFIX}/mutable/versions/v1"), None).await;
    assert_eq!(
        text(&read.body, "/ReleaseNotes"),
        "second cut",
        "the read reports the notes the update stored, got {:?}",
        read.body
    );

    assert_eq!(
        create_alias(&router, "mutable", "current", "v1", json!({}))
            .await
            .status,
        201,
        "setup: the alias must be created"
    );
    active_alias(&router, "mutable", "current").await;

    let moved = call(
        &router,
        "PUT",
        &format!("{PREFIX}/mutable/aliases/current"),
        Some(json!({ "RuntimeVersion": "v2", "Description": "migrated" })),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "UpdateRuntimeAlias must be served, got {} with {:?}",
        moved.status, moved.body
    );
    assert_eq!(
        text(&moved.body, "/State"),
        "UPDATING",
        "an alias being moved to a new version is UPDATING, got {:?}",
        moved.body
    );
    assert_eq!(
        text(&moved.body, "/RuntimeVersionArn"),
        version_arn("mutable", "v2"),
        "the alias now names the ARN of the version it was moved to, got {:?}",
        moved.body
    );
    assert_eq!(
        text(&moved.body, "/RuntimeName"),
        "mutable",
        "the answer names the runtime the alias belongs to, got {:?}",
        moved.body
    );

    let settled = active_alias(&router, "mutable", "current").await;
    assert_eq!(
        text(&settled.body, "/RuntimeVersion"),
        "v2",
        "the moved alias points at its new version once the move settles, got {:?}",
        settled.body
    );
    assert_eq!(
        text(&settled.body, "/Description"),
        "migrated",
        "the update stores the description it carried, got {:?}",
        settled.body
    );

    // An alias can only be moved to a version its own runtime holds.
    let refused = call(
        &router,
        "PUT",
        &format!("{PREFIX}/mutable/aliases/current"),
        Some(json!({ "RuntimeVersion": "v9" })),
    )
    .await;
    assert_refusal(
        "an alias moved to a version that is not there",
        &refused,
        404,
        "ResourceNotFoundException",
        VERSION_ABSENT,
    );
}

/// RULE: the three creates are `@idempotent` — a repeat that asks for the resource the name
/// already holds is a retry and answers with it, and a repeat that asks for something else
/// under that name conflicts. `CreateRuntimeVersion`'s `DryRun` "validat[es] without
/// creating a new runtime version. ... No runtime version is created and no changes are
/// made."
#[tokio::test]
async fn a_repeated_create_is_a_retry_and_a_dry_run_creates_nothing() {
    let router = emulator();

    let first = create_runtime(&router, "idem", json!({ "Description": "the one" })).await;
    assert_eq!(first.status, 202, "setup: the runtime must be created");
    let retry = create_runtime(&router, "idem", json!({ "Description": "the one" })).await;
    assert_eq!(
        retry.status, 202,
        "a retry of a create that completed succeeds, got {} with {:?}",
        retry.status, retry.body
    );
    assert_eq!(
        text(&retry.body, "/Created"),
        text(&first.body, "/Created"),
        "a retry answers with the runtime the first call created, got {:?}",
        retry.body
    );
    let conflict = create_runtime(&router, "idem", json!({ "Description": "another" })).await;
    assert_refusal(
        "a different runtime under a name already held",
        &conflict,
        409,
        "ResourceConflictException",
        RUNTIME_TAKEN,
    );

    let first = create_version(&router, "idem", "v1", "registry/image:v1", json!({})).await;
    assert_eq!(first.status, 201, "setup: the version must be created");
    let retry = create_version(&router, "idem", "v1", "registry/image:v1", json!({})).await;
    assert_eq!(
        text(&retry.body, "/Created"),
        text(&first.body, "/Created"),
        "a retry answers with the version the first call created, got {:?}",
        retry.body
    );
    let conflict = create_version(&router, "idem", "v1", "registry/image:other", json!({})).await;
    assert_refusal(
        "a different image under a version name already held",
        &conflict,
        409,
        "ResourceConflictException",
        VERSION_TAKEN,
    );

    active_version(&router, "idem", "v1").await;
    let first = create_alias(&router, "idem", "current", "v1", json!({})).await;
    assert_eq!(first.status, 201, "setup: the alias must be created");
    let retry = create_alias(&router, "idem", "current", "v1", json!({})).await;
    assert_eq!(
        text(&retry.body, "/Created"),
        text(&first.body, "/Created"),
        "a retry answers with the alias the first call created, got {:?}",
        retry.body
    );
    let conflict = create_alias(
        &router,
        "idem",
        "current",
        "v1",
        json!({ "Description": "something else" }),
    )
    .await;
    assert_refusal(
        "a different alias under a name already held",
        &conflict,
        409,
        "ResourceConflictException",
        ALIAS_TAKEN,
    );

    // A dry run validates and writes nothing: the version it describes is not there
    // afterwards, and a real create of the same name then succeeds.
    let dry = create_version(
        &router,
        "idem",
        "v2",
        "registry/image:v2",
        json!({ "DryRun": true }),
    )
    .await;
    assert_eq!(
        dry.status, 201,
        "a dry run is served, got {} with {:?}",
        dry.status, dry.body
    );
    let absent = call(&router, "GET", &format!("{PREFIX}/idem/versions/v2"), None).await;
    assert_refusal(
        "the version a dry run described",
        &absent,
        404,
        "ResourceNotFoundException",
        VERSION_ABSENT,
    );
    let listed = call(&router, "GET", &format!("{PREFIX}/idem/versions"), None).await;
    assert_eq!(
        listed_names("ListRuntimeVersions", &listed),
        vec!["v1".to_string()],
        "a dry run leaves the runtime's versions as they were, got {:?}",
        listed.body
    );
    let real = create_version(&router, "idem", "v2", "registry/image:v2", json!({})).await;
    assert_eq!(
        real.status, 201,
        "the name a dry run described is still free, got {} with {:?}",
        real.status, real.body
    );

    // A dry run is still validated against the live tree.
    let refused = create_version(
        &router,
        "absent.runtime",
        "v1",
        "registry/image:v1",
        json!({ "DryRun": true }),
    )
    .await;
    assert_refusal(
        "a dry run under a runtime this account does not hold",
        &refused,
        404,
        "ResourceNotFoundException",
        CREATE_VERSION_RUNTIME_UNUSABLE,
    );
}

/// RULE: each listing is `@paginated` over one stable total order, serving at most the
/// `MaxResults` the request asked for and a `NextToken` only while items are left.
///
/// The rows are two page sizes over a set created out of order, so what is asserted is the
/// service's order and not the order of creation.
#[tokio::test]
async fn a_listing_pages_over_one_stable_order() {
    let router = emulator();
    for name in ["cherry", "apple", "banana"] {
        runtime(&router, name).await;
    }

    for page_size in [1_usize, 2] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..8 {
            let query = match &token {
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let page = call(&router, "GET", &format!("{PREFIX}{query}"), None).await;
            assert_eq!(
                page.status, 200,
                "case page size {page_size}: ListRuntimes must be served, got {} with {:?}",
                page.status, page.body
            );
            let names = listed_names("ListRuntimes", &page);
            assert!(
                names.len() <= page_size,
                "case page size {page_size}: a page carries at most what the request asked \
                 for, got {:?}",
                page.body
            );
            seen.extend(names);
            token = at(&page.body, "/NextToken").as_str().map(ToString::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            vec![
                "apple".to_string(),
                "banana".to_string(),
                "cherry".to_string()
            ],
            "case page size {page_size}: paging to exhaustion reports every runtime once, in \
             one order"
        );
    }
}

/// RULE: a create whose `Name` is already held in the scope that name is unique in is refused
/// with the one FIXED sentence this tree states a name collision in — the kind of resource
/// the create asked for followed by `already exists`, and nothing else. The sentence has no
/// variable part, so it is the same whatever the colliding name is and whatever state the
/// holder is in.
///
/// The rows vary what the rule generalises over for a RUNTIME, whose `Name` is unique within
/// the account and Region: the name's length and character classes (the bounds of
/// `RuntimeName`'s `@length`/`@pattern`, from `smithy_query query="shape"
/// shape="RuntimeName"`), and the state of the holder the name collides with — an ACTIVE one
/// and one already scheduled for deletion.
#[tokio::test]
async fn a_runtime_name_already_held_is_refused_by_the_kind_of_resource_alone() {
    let router = emulator();

    // `RuntimeName` is `@length(min: 2, max: 128)` with
    // `@pattern ^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$`, so the rows span the shortest and
    // the longest name it admits, every punctuation character it allows, and digits alone.
    let longest = format!("a{}z", "b".repeat(126));
    let names = [
        ("the shortest name the length bound admits", "ab"),
        ("the longest name the length bound admits", longest.as_str()),
        ("every punctuation character the pattern allows", "py_3.14-rc"),
        ("digits alone", "90"),
    ];

    for (row, name) in names {
        let created = create_runtime(&router, name, json!({ "Description": "the holder" })).await;
        assert_eq!(
            created.status, 202,
            "case {row:?}: setup: CreateRuntime({name:?}) must succeed, got {} with {:?}",
            created.status, created.body
        );

        for holder in ["ACTIVE", "PENDING_DELETION"] {
            if holder == "PENDING_DELETION" {
                let scheduled = call_with(
                    &router,
                    "DELETE",
                    &format!("{PREFIX}/{name}"),
                    &[(
                        "x-amzn-runtime-recovery-window-in-days",
                        "7".to_string(),
                    )],
                )
                .await;
                assert_eq!(
                    scheduled.status, 202,
                    "case {row:?}: setup: the delete that schedules {name:?} must be accepted, \
                     got {} with {:?}",
                    scheduled.status, scheduled.body
                );
            }
            let read = call(&router, "GET", &format!("{PREFIX}/{name}"), None).await;
            assert_eq!(
                text(&read.body, "/State"),
                holder,
                "case {row:?}: setup: the holder of {name:?} must be {holder}, got {:?}",
                read.body
            );

            let case = format!("{row}, held by a {holder} runtime");
            let conflict =
                create_runtime(&router, name, json!({ "Description": "a different runtime" }))
                    .await;
            assert_refusal(
                &case,
                &conflict,
                409,
                "ResourceConflictException",
                RUNTIME_TAKEN,
            );
            let message = refusal_message(&conflict);
            assert!(
                !message.contains(name),
                "case {case:?}: the refusal states no part of the request, but it echoed the \
                 requested name: {message:?}"
            );
        }
    }
}

/// RULE, for the two CHILDREN of a runtime, whose `Name` is unique within that runtime: the
/// same fixed collision sentence, naming the child's kind and nothing else — not the
/// colliding name and not the runtime it would have been created under.
///
/// The rows span both kinds of child and, for each, a holder that is ACTIVE and one already
/// scheduled for deletion.
#[tokio::test]
async fn a_child_name_already_held_is_refused_by_the_kind_of_resource_alone() {
    let router = emulator();
    runtime(&router, "taken.names").await;
    for version in ["v1", "v2"] {
        let created = create_version(
            &router,
            "taken.names",
            version,
            &format!("registry/image:{version}"),
            json!({}),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "setup: the version {version:?} must be created, got {} with {:?}",
            created.status, created.body
        );
        active_version(&router, "taken.names", version).await;
    }
    let created = create_alias(&router, "taken.names", "live", "v1", json!({})).await;
    assert_eq!(
        created.status, 201,
        "setup: the alias must be created, got {} with {:?}",
        created.status, created.body
    );
    active_alias(&router, "taken.names", "live").await;

    // `v1` keeps the alias pointing at it and stays ACTIVE; `v2` is the one scheduled for
    // deletion, so each kind is tested against both holder states.
    let scheduled = call_with(
        &router,
        "DELETE",
        &format!("{PREFIX}/taken.names/versions/v2"),
        &[("x-amzn-runtime-recovery-window-in-days", "7".to_string())],
    )
    .await;
    assert_eq!(
        scheduled.status, 202,
        "setup: the delete that schedules v2 must be accepted, got {} with {:?}",
        scheduled.status, scheduled.body
    );

    for (case, version, holder) in [
        ("a version name an ACTIVE version holds", "v1", "ACTIVE"),
        (
            "a version name a scheduled version holds",
            "v2",
            "PENDING_DELETION",
        ),
    ] {
        let read = call(
            &router,
            "GET",
            &format!("{PREFIX}/taken.names/versions/{version}"),
            None,
        )
        .await;
        assert_eq!(
            text(&read.body, "/State"),
            holder,
            "case {case:?}: setup: the holder must be {holder}, got {:?}",
            read.body
        );

        let conflict = create_version(
            &router,
            "taken.names",
            version,
            "registry/image:something-else",
            json!({}),
        )
        .await;
        assert_refusal(
            case,
            &conflict,
            409,
            "ResourceConflictException",
            VERSION_TAKEN,
        );
        let message = refusal_message(&conflict);
        assert!(
            !message.contains(version) && !message.contains("taken.names"),
            "case {case:?}: the refusal states neither the colliding name nor its runtime, but \
             it answered {message:?}"
        );
    }

    for holder in ["ACTIVE", "PENDING_DELETION"] {
        if holder == "PENDING_DELETION" {
            let scheduled = call_with(
                &router,
                "DELETE",
                &format!("{PREFIX}/taken.names/aliases/live"),
                &[("x-amzn-runtime-recovery-window-in-days", "7".to_string())],
            )
            .await;
            assert_eq!(
                scheduled.status, 202,
                "setup: the delete that schedules the alias must be accepted, got {} with {:?}",
                scheduled.status, scheduled.body
            );
        }
        let read = call(
            &router,
            "GET",
            &format!("{PREFIX}/taken.names/aliases/live"),
            None,
        )
        .await;
        assert_eq!(
            text(&read.body, "/State"),
            holder,
            "setup: the alias holder must be {holder}, got {:?}",
            read.body
        );

        let case = format!("an alias name a {holder} alias holds");
        let conflict = create_alias(
            &router,
            "taken.names",
            "live",
            "v1",
            json!({ "Description": "a different alias" }),
        )
        .await;
        assert_refusal(
            &case,
            &conflict,
            409,
            "ResourceConflictException",
            ALIAS_TAKEN,
        );
        let message = refusal_message(&conflict);
        assert!(
            !message.contains("live") && !message.contains("taken.names"),
            "case {case:?}: the refusal states neither the colliding name nor its runtime, but \
             it answered {message:?}"
        );
    }
}
