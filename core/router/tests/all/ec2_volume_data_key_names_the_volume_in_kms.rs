// SPDX-License-Identifier: CC0-1.0

//! The data key an encrypted EBS volume is wrapped with, requested of AWS KMS for THAT
//! volume and auditable as such in CloudTrail event history.
//!
//! RULE: creating an encrypted EBS volume makes Amazon EBS request a data key from KMS under
//! the key that protects the volume — the one the request names, and otherwise the key of the
//! snapshot the volume restores — and that request names the volume it is for in its
//! encryption context, as the entry `aws:ebs:id` carrying the new volume's id. KMS records
//! the call as a management event of `kms.amazonaws.com` whose `requestParameters` carry both
//! the key and that context, and whose `resources` name the key the call acted on by its own
//! ARN — so a reader of the account's trail can find every use of a key and tell WHICH volume
//! each use was for, which is what key-usage monitoring and any key policy condition keyed on
//! the EBS encryption context rest on. A create that names no key asks nothing of KMS, and
//! one data key is requested per volume created.
//!
//! Only a cross-service suite can pin this: the volume is Amazon EC2's, the data key is
//! KMS's, and the record is read back through `cloudtrail:LookupEvents` — three services over
//! ONE engine, as `core/router/src/lib.rs` mounts them. The EC2 crate's own suite
//! (`services/service-com-amazonaws-ec2-amazonec2/tests/all/restored_volume_encryption_key.rs`)
//! pins which key a restored volume is protected by, which it can answer without a KMS.
//!
//! The rows span what the rule generalises over: a volume created straight under a key, a
//! volume restored from an encrypted snapshot under a SECOND key, and a volume created under
//! no key at all.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The entry Amazon EBS binds a volume's data key to, and the operation it asks for that key
/// with — spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make this suite pass.
const EBS_CONTEXT_ENTRY: &str = "aws:ebs:id";
const DATA_KEY_OPERATION: &str = "GenerateDataKeyWithoutPlaintext";

/// The `eventSource` a record of a KMS call carries, and the type CloudTrail names a KMS key
/// by among the resources a call acted on.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";
const KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// How wide a window the lookups below ask for, in seconds either side of the call. Generous
/// on purpose: the window exercises `StartTime`/`EndTime`, it times nothing.
const LOOKUP_WINDOW_SECONDS: i64 = 3_600;

/// How long a poll keeps looking for a record before giving up, and how long it waits between
/// looks. The deadline is generous, so nothing here depends on how fast the host runs.
const RECORD_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator carrying Amazon EC2, AWS KMS and CloudTrail over ONE shared engine, as the
/// production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it routes the request and names the Region it is served in.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`; the signature is
/// never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One ec2Query action, answered with its HTTP status and XML body.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One ec2Query action that must be served, answered with its XML body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = ec2(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must be served, got {status} with {body}"
    );
    body
}

/// One awsJson1_1 call to `signing_name`, answered with its status and parsed body.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create one symmetric KMS key through KMS's own `CreateKey` and answer its ARN.
async fn create_key(router: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = json_call(
        router,
        "kms",
        "TrentService",
        "CreateKey",
        &json!({"Description": case}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must be served, got {status} with {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports an Arn, got {created}"))
        .to_string()
}

/// Every CloudTrail record of a KMS data-key request, as its parsed `CloudTrailEvent`
/// document.
async fn data_key_records(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    looked_up(router, case, "EventName", DATA_KEY_OPERATION).await
}

/// `cloudtrail:LookupEvents` filtered on one attribute over a window holding every call this
/// suite makes, as each matching event's parsed `CloudTrailEvent` document.
async fn looked_up(
    router: &MultiServiceRouter,
    case: &str,
    attribute_key: &str,
    attribute_value: &str,
) -> Vec<Value> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock at or after the epoch")
        .as_secs() as i64;
    let (status, answered) = json_call(
        router,
        "cloudtrail",
        "CloudTrail_20131101",
        "LookupEvents",
        &json!({
            "LookupAttributes": [{
                "AttributeKey": attribute_key,
                "AttributeValue": attribute_value,
            }],
            "StartTime": now - LOOKUP_WINDOW_SECONDS,
            "EndTime": now + LOOKUP_WINDOW_SECONDS,
            "MaxResults": 50,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: LookupEvents must be served, got {status} with {answered}"
    );
    answered["Events"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: LookupEvents reports Events, got {answered}"))
        .iter()
        .map(|event| {
            let document = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an event carries its document: {event}"));
            serde_json::from_str(document)
                .unwrap_or_else(|error| panic!("case {case:?}: the document is JSON ({error})"))
        })
        .collect()
}

/// The data-key records whose encryption context names `volume_id`, polled until at least one
/// is there or the generous deadline passes.
async fn records_naming(router: &MultiServiceRouter, case: &str, volume_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + RECORD_DEADLINE;
    loop {
        let naming: Vec<Value> = data_key_records(router, case)
            .await
            .into_iter()
            .filter(|record| {
                record["requestParameters"]["encryptionContext"][EBS_CONTEXT_ENTRY]
                    == json!(volume_id)
            })
            .collect();
        if !naming.is_empty() {
            return naming;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a {DATA_KEY_OPERATION} naming {volume_id} in its {EBS_CONTEXT_ENTRY} \
             context must be recorded, got {:?}",
            data_key_records(router, case).await
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The volume id an `ec2:CreateVolume` answer reports.
fn volume_id_of(case: &str, body: &str) -> String {
    let volume_id = element(body, "volumeId");
    assert!(
        volume_id.starts_with("vol-"),
        "case {case:?}: CreateVolume reports a minted volume id, got {body}"
    );
    volume_id
}

/// Wait until `volume_id` reports `available`, which is the state a volume whose key PRODUCED
/// its data key settles in — a volume whose key refused it is taken back instead, so this is
/// what says the data-key request was served. Polled until it holds or a generous deadline
/// passes, so nothing here depends on how fast the host runs.
async fn until_available(router: &MultiServiceRouter, case: &str, volume_id: &str) {
    let deadline = Instant::now() + RECORD_DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            case,
            "DescribeVolumes",
            &[("VolumeId.1", volume_id)],
        )
        .await;
        if element(&described, "status") == "available" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} must reach available, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the data key of an encrypted volume is requested under the key that protects the
/// volume and names that volume in its encryption context — once per volume — and a volume
/// created under no key asks for none.
#[tokio::test]
async fn an_encrypted_volumes_data_key_is_requested_under_its_own_key_naming_the_volume() {
    let router = emulator();
    let first_key = create_key(&router, "the key the volume is created under").await;
    let second_key = create_key(&router, "the key the restore names instead").await;
    let zone = format!("{REGION}a");

    // A volume created STRAIGHT under a key.
    let case = "a volume created under a named key";
    let created = ec2_ok(
        &router,
        case,
        "CreateVolume",
        &[
            ("AvailabilityZone", &zone),
            ("Size", "8"),
            ("Encrypted", "true"),
            ("KmsKeyId", &first_key),
        ],
    )
    .await;
    let volume_id = volume_id_of(case, &created);
    let records = records_naming(&router, case, &volume_id).await;
    assert_eq!(
        records.len(),
        1,
        "case {case:?}: one data key is requested per volume created, got {records:?}"
    );
    let record = &records[0];
    assert_eq!(
        record["eventSource"],
        json!(KMS_EVENT_SOURCE),
        "case {case:?}: the record names the service that served the call, got {record}"
    );
    assert_eq!(
        record["requestParameters"]["keyId"],
        json!(first_key),
        "case {case:?}: the data key is requested under the volume's own key, got {record}"
    );
    assert_eq!(
        record["requestParameters"]["encryptionContext"],
        json!({EBS_CONTEXT_ENTRY: volume_id}),
        "case {case:?}: the context names the volume and nothing else, got {record}"
    );
    assert_eq!(
        record["errorCode"],
        Value::Null,
        "case {case:?}: a key that served refuses nothing, got {record}"
    );
    // The record names the KEY it acted on, which is what makes every use of one key a
    // lookup rather than a scan: the same record is selected by `ResourceName` alone.
    assert_eq!(
        record["resources"],
        json!([{
            "accountId": engine::EMULATOR_ACCOUNT_ID,
            "type": KEY_RESOURCE_TYPE,
            "ARN": first_key,
        }]),
        "case {case:?}: the record names the key it acted on, got {record}"
    );
    let by_key = looked_up(&router, case, "ResourceName", &first_key).await;
    assert!(
        by_key.iter().any(|found| {
            found["eventName"] == json!(DATA_KEY_OPERATION)
                && found["requestParameters"]["encryptionContext"]
                    == json!({EBS_CONTEXT_ENTRY: volume_id})
        }),
        "case {case:?}: a lookup by the key finds the data key requested under it, got \
         {by_key:?}"
    );

    // A volume RESTORED from that volume's snapshot, naming a SECOND key: the data key
    // follows the key the restore names, and names the NEW volume.
    let case = "a volume restored under a second key";
    let snapshot = ec2_ok(
        &router,
        case,
        "CreateSnapshot",
        &[("VolumeId", &volume_id)],
    )
    .await;
    let snapshot_id = element(&snapshot, "snapshotId");
    assert!(
        snapshot_id.starts_with("snap-"),
        "case {case:?}: CreateSnapshot reports a minted id, got {snapshot}"
    );
    let restored = ec2_ok(
        &router,
        case,
        "CreateVolume",
        &[
            ("AvailabilityZone", &zone),
            ("SnapshotId", &snapshot_id),
            ("Encrypted", "true"),
            ("KmsKeyId", &second_key),
        ],
    )
    .await;
    let restored_id = volume_id_of(case, &restored);
    let records = records_naming(&router, case, &restored_id).await;
    assert_eq!(
        records.len(),
        1,
        "case {case:?}: one data key is requested per volume created, got {records:?}"
    );
    assert_eq!(
        records[0]["requestParameters"]["keyId"],
        json!(second_key),
        "case {case:?}: the data key follows the key the restore named, got {:?}",
        records[0]
    );
    assert_eq!(
        records[0]["requestParameters"]["encryptionContext"],
        json!({EBS_CONTEXT_ENTRY: restored_id}),
        "case {case:?}: the context names the volume just created, got {:?}",
        records[0]
    );

    // A volume restored under the SNAPSHOT's own key, which the restore does not name: the
    // data key is requested under that key, and the volume — whose key produced its data key
    // — settles `available` rather than being taken back.
    let case = "a volume restored under the snapshot's own key";
    let inherited = ec2_ok(
        &router,
        case,
        "CreateVolume",
        &[("AvailabilityZone", &zone), ("SnapshotId", &snapshot_id)],
    )
    .await;
    let inherited_id = volume_id_of(case, &inherited);
    let records = records_naming(&router, case, &inherited_id).await;
    assert_eq!(
        records.len(),
        1,
        "case {case:?}: one data key is requested per volume created, got {records:?}"
    );
    assert_eq!(
        records[0]["requestParameters"]["keyId"],
        json!(first_key),
        "case {case:?}: the data key is requested under the snapshot's key, got {:?}",
        records[0]
    );
    until_available(&router, case, &inherited_id).await;
    until_available(&router, "a volume restored under a second key", &restored_id).await;

    // A volume created under NO key: nothing is asked of KMS for it, so no record names it —
    // and the three volumes above are still the only data-key requests on the trail.
    let case = "a volume created under no key";
    let plain = ec2_ok(
        &router,
        case,
        "CreateVolume",
        &[("AvailabilityZone", &zone), ("Size", "4")],
    )
    .await;
    let plain_id = volume_id_of(case, &plain);
    let every_record = data_key_records(&router, case).await;
    assert_eq!(
        every_record.len(),
        3,
        "case {case:?}: only the three encrypted volumes asked for a data key, got \
         {every_record:?}"
    );
    assert!(
        !every_record.iter().any(|record| {
            record["requestParameters"]["encryptionContext"][EBS_CONTEXT_ENTRY] == json!(plain_id)
        }),
        "case {case:?}: no data key is requested for a volume created under no key, got \
         {every_record:?}"
    );
}
