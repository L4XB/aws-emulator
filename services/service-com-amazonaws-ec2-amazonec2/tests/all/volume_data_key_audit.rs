// SPDX-License-Identifier: CC0-1.0

//! The data key an encrypted EBS volume is wrapped with, and what the account's event
//! history says about the call that drew it — end to end over the wire.
//!
//! Every case drives the real HTTP path: an `ec2Query` form POST through the router's
//! `dispatch` for Amazon EC2 and an `awsJson1_1` POST for AWS KMS, with the two mounted on
//! ONE shared engine exactly as the assembled router mounts them. Nothing reaches into
//! either service's state struct: every key is minted through KMS's own API and every
//! record is read out of the shared log the recorder writes into
//! (`service_common::management_events::ManagementEventLog`, which is the store CloudTrail's
//! `LookupEvents` serves from), as the very document that lookup reports.
//!
//! TWO RULES, both about the pair of members an encrypted volume names its key with:
//!
//! 1. An encrypted volume's data key is drawn FOR THAT VOLUME, so the request Amazon EBS
//!    makes of the key names the volume it is for: one data key per volume, drawn under an
//!    encryption context whose `aws:ebs:id` entry carries that volume's own id — which is
//!    what the account's record of the call reports in its `requestParameters`, so a key
//!    owner can tell which volume each of their key's data keys was drawn for. A volume
//!    under no customer managed key draws none.
//! 2. A `KmsKeyId` only names HOW a volume is encrypted — "if KmsKeyId is specified, the
//!    encrypted state must be true" (`CreateVolumeRequest$KmsKeyId`) — so naming one without
//!    asking for encryption is a parameter DEPENDENCY, refused with the sentence EC2 words
//!    that class with: the member the request GAVE in square brackets and the member it left
//!    out plainly.
//!
//! The rows span what each rule generalises over rather than one recorded request: WHICH
//! FORM the key reference takes (a key id, a key ARN, an alias), HOW MANY volumes one key
//! serves, whether the volume names a key at all, whether it is encrypted at all, and — for
//! rule 2 — how the request spells the encryption it did not ask for (the member absent, and
//! the member set to false), with the pair held together served either way.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_kms_trentservice as kms;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::launch_volume_encryption_key::{key, kms_ok, REGION};

/// The zone every volume here is created in: one of the Region every call is signed for.
const ZONE: &str = "us-west-2a";

/// The `eventSource` of the service a data-key call is a call OF, and the operation Amazon
/// EBS performs on the key — spelled out here rather than imported from either service crate,
/// so a wrong constant in the implementation cannot make this suite pass.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";
const DATA_KEY_OPERATION: &str = "GenerateDataKeyWithoutPlaintext";

/// The encryption-context entry the VOLUME a data key is drawn for is named under, likewise
/// spelled out here.
const VOLUME_CONTEXT_KEY: &str = "aws:ebs:id";

/// The refusal a request naming a key without asking for encryption is answered with, and
/// EC2's whole sentence for it — the member the request gave is bracketed.
const DEPENDENCY_CODE: &str = "InvalidParameterDependency";
const DEPENDENCY_MESSAGE: &str =
    "The parameter [KmsKeyId] requires the parameter Encrypted to be set.";

/// An alias of the form KMS publishes, for the row that names the key by one.
const ALIAS: &str = "alias/volume-data-keys";

/// How long a look for the clock-owed move keeps looking before giving up. Generous: the
/// move is due in well under a second, so a loaded host is never the reason a case fails.
const WAIT_DEADLINE: Duration = Duration::from_secs(60);

/// How long a look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// Amazon EC2 and AWS KMS over ONE shared engine, with the engine handed back so a case can
/// read the account's event history the way a lookup over it does.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(kms::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Every record of a data-key call in the account's event history, in the order they were
/// written, as the documents `LookupEvents` reports.
fn data_key_records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<service_common::management_events::ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
        .filter(|event| {
            event["eventSource"] == json!(KMS_EVENT_SOURCE)
                && event["eventName"] == json!(DATA_KEY_OPERATION)
        })
        .collect()
}

/// The encryption context a record of a data-key call carries.
fn recorded_context(record: &Value) -> Value {
    record["requestParameters"]["encryptionContext"].clone()
}

/// The context a data key drawn for `volume_id` must have been drawn under: one entry, naming
/// that volume.
fn context_naming(volume_id: &str) -> Value {
    Value::Object(Map::from_iter([(
        VOLUME_CONTEXT_KEY.to_string(),
        Value::String(volume_id.to_string()),
    )]))
}

/// One volume created in [`ZONE`] with `extra` beside the members every row carries,
/// answering the volume id it was accepted under.
async fn create_volume(router: &MultiServiceRouter, case: &str, extra: Params) -> String {
    let mut params = vec![
        p("AvailabilityZone", ZONE),
        p("VolumeType", "gp3"),
        p("Size", "4"),
    ];
    params.extend(extra);
    let (status, body) = call(router, REGION, "CreateVolume", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must answer 200, got {status} with {body}"
    );
    element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {body}"))
}

/// The state the volume `volume_id` settles in once the clock-owed move falls due, or the
/// error code a describe of a withdrawn one answers.
///
/// Looked for until the deadline passes rather than waited out, so the answer is the one the
/// clock settled on however fast the host runs.
async fn fate(router: &MultiServiceRouter, case: &str, volume_id: &str) -> String {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            REGION,
            "DescribeVolumes",
            &[p("VolumeId.1", volume_id)],
        )
        .await;
        let settled = if status == 200 {
            element(&body, "status").filter(|state| state != "creating")
        } else {
            Some(error_code(&body)).filter(|code| !code.is_empty())
        };
        if let Some(settled) = settled {
            return settled;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} must leave `creating`, last answer {status} {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the data-key table: the case, the members it adds to the create, the key
/// reference the record must name (or `None` for a volume that draws no data key at all).
type DataKeyRow = (&'static str, Params, Option<String>);

/// RULE 1: the data key of an encrypted volume is drawn for THAT volume, under an encryption
/// context naming it, and the account's record of the call reports that context.
#[tokio::test]
async fn an_encrypted_volumes_data_key_is_drawn_under_the_volume_it_protects() {
    let (router, engine) = emulator();
    let case = "the key every row of this table names";
    let key_id = key(&router, case).await;
    let described = kms_ok(&router, case, "DescribeKey", json!({ "KeyId": key_id.clone() })).await;
    let key_arn = described["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey names the key's ARN, got {described}"))
        .to_string();
    kms_ok(
        &router,
        case,
        "CreateAlias",
        json!({ "AliasName": ALIAS, "TargetKeyId": key_id.clone() }),
    )
    .await;

    let rows: Vec<DataKeyRow> = vec![
        (
            "a key named by its key id",
            vec![p("Encrypted", "true"), p("KmsKeyId", key_id.clone())],
            Some(key_id.clone()),
        ),
        (
            "the same key named by its ARN",
            vec![p("Encrypted", "true"), p("KmsKeyId", key_arn.clone())],
            Some(key_arn.clone()),
        ),
        (
            "the same key named by an alias of it",
            vec![p("Encrypted", "true"), p("KmsKeyId", ALIAS)],
            Some(ALIAS.to_string()),
        ),
        (
            "a second volume under that same key",
            vec![p("Encrypted", "true"), p("KmsKeyId", key_id.clone())],
            Some(key_id.clone()),
        ),
        (
            "an encrypted volume naming no key of its own",
            vec![p("Encrypted", "true")],
            None,
        ),
        ("a volume that is not encrypted", vec![], None),
    ];

    let mut contexts: Vec<Value> = Vec::new();
    for (case, extra, named_key) in rows {
        let before = data_key_records(&engine).len();
        let volume_id = create_volume(&router, case, extra).await;
        let records = data_key_records(&engine);
        let drawn = &records[before..];
        let Some(named_key) = named_key else {
            assert!(
                drawn.is_empty(),
                "case {case:?}: no data key is drawn for {volume_id}, got {drawn:?}"
            );
            continue;
        };
        assert_eq!(
            drawn.len(),
            1,
            "case {case:?}: exactly one data key is drawn for {volume_id}, got {drawn:?}"
        );
        let record = &drawn[0];
        assert_eq!(
            record["requestParameters"]["keyId"],
            json!(named_key),
            "case {case:?}: the record names the key the request did, got {record}"
        );
        let context = recorded_context(record);
        assert_eq!(
            context,
            context_naming(&volume_id),
            "case {case:?}: expected the context naming {volume_id}, got {context}"
        );
        contexts.push(context);

        // The key served the data key, so the volume it was drawn for comes into being: the
        // round trip a later reader makes reports it `available` rather than gone.
        let settled = fate(&router, case, &volume_id).await;
        assert_eq!(
            settled, "available",
            "case {case:?}: {volume_id} must reach available, got {settled:?}"
        );
    }

    // A data key belongs to ONE volume: no two of the calls above were made under the same
    // context, however the key they were made on was named.
    let mut rendered: Vec<String> = contexts.iter().map(ToString::to_string).collect();
    rendered.sort();
    rendered.dedup();
    assert_eq!(
        rendered.len(),
        contexts.len(),
        "each volume's data key is drawn under its own context, got {contexts:?}"
    );
}

/// RULE 2: a key named without the encryption it belongs to is refused for the member the
/// request left out, in the sentence EC2 words that class with.
#[tokio::test]
async fn a_key_named_without_the_encryption_it_belongs_to_is_refused_with_its_sentence() {
    let (router, _engine) = emulator();
    let key_id = key(&router, "the key the rows name").await;

    let rows: Vec<(&str, Params)> = vec![
        (
            "a key with the encryption member absent",
            vec![p("KmsKeyId", key_id.clone())],
        ),
        (
            "a key with the encryption member set to false",
            vec![p("Encrypted", "false"), p("KmsKeyId", key_id.clone())],
        ),
    ];

    for (case, extra) in rows {
        let mut params = vec![
            p("AvailabilityZone", ZONE),
            p("VolumeType", "gp3"),
            p("Size", "4"),
        ];
        params.extend(extra);
        let (status, body) = call(&router, REGION, "CreateVolume", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the dependency is refused 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            DEPENDENCY_CODE,
            "case {case:?}: expected {DEPENDENCY_CODE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            DEPENDENCY_MESSAGE,
            "case {case:?}: expected {DEPENDENCY_MESSAGE:?}, got {body}"
        );

        // Nothing was created: the refusal is about the request, so the account holds no
        // volume from it.
        let (status, body) = call(&router, REGION, "DescribeVolumes", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeVolumes must answer 200, got {status} with {body}"
        );
        assert!(
            !body.contains("<volumeId>"),
            "case {case:?}: a refused create leaves no volume, got {body}"
        );
    }

    // And the pair HELD TOGETHER is served, so the refusal is about the pair rather than
    // about the key.
    let case = "the pair held together";
    let volume_id = create_volume(
        &router,
        case,
        vec![p("Encrypted", "true"), p("KmsKeyId", key_id)],
    )
    .await;
    let settled = fate(&router, case, &volume_id).await;
    assert_eq!(
        settled, "available",
        "case {case:?}: {volume_id} must reach available, got {settled:?}"
    );
}

/// The effective regional key participates in the same post-acceptance decision as
/// an explicit key. A repeat with the same client token must not allocate another disk.
#[tokio::test]
async fn inherited_key_is_checked_once_for_the_accepted_volume_and_again_for_a_new_one() {
    let (router, engine) = emulator();
    let case = "inherited regional key";
    let key_id = key(&router, case).await;
    let (status, body) = call(
        &router,
        REGION,
        "ModifyEbsDefaultKmsKeyId",
        &[p("KmsKeyId", &key_id)],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        call(&router, REGION, "EnableEbsEncryptionByDefault", &[])
            .await
            .0,
        200
    );
    let params = vec![p("ClientToken", "same-local-request")];
    let first = create_volume(&router, case, params.clone()).await;
    assert_eq!(fate(&router, case, &first).await, "available");
    assert_eq!(create_volume(&router, case, params).await, first);
    let history = data_key_records(&engine);
    assert_eq!(history.len(), 1);
    assert_eq!(recorded_context(&history[0]), context_naming(&first));
    kms_ok(&router, case, "DisableKey", json!({"KeyId": key_id})).await;
    let next = create_volume(&router, case, vec![]).await;
    assert_ne!(next, first);
    assert_eq!(fate(&router, case, &next).await, "InvalidVolume.NotFound");
    assert_eq!(fate(&router, case, &first).await, "available");
}
