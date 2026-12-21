// SPDX-License-Identifier: CC0-1.0

//! The ARTIFACT a network-migration mapping run writes for each segment it translates, end
//! to end over HTTP and through the emulator's own Amazon S3.
//!
//! RULE under test. A mapper segment is reported BY the network construct it was translated
//! from and by the artifact the run wrote for it: its `name` is that construct's name joined
//! to the block the construct covers, its `description` is what it was generated using, its
//! `outputS3Configuration` is where the object store took the artifact and its `checksum` is
//! the SHA-256 of the bytes stored there — so a client following the documented flow fetches
//! the artifact from that location and verifies it against that hash. A segment of a plan
//! with no cross-account target names no `targetAccount` at all. A run whose artifact no
//! object store took claims neither a location nor a hash of one, and still translates the
//! segment.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the object store is MOUNTED
//! beside this service on one engine — what the assembled emulator does — so the artifact a
//! segment points at is read back out of Amazon S3 itself rather than from anything this
//! service claims. The store is reached directly only to carry a stored instant into the
//! past, because waiting for one would make the outcome depend on how fast the host runs.
//!
//! The harness is the one `inventory_import.rs` defines (`Imports`), this target's one
//! assembly of this service beside the object store; what the listing reports for a run
//! whose artifacts nothing took — an emulator with no object store beside this service — is
//! `network_migration_mapper_segments.rs`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::EMULATOR_ACCOUNT;
use crate::inventory_import::{Imports, BUCKET, REGION};
use service_com_amazonaws_mgn_applicationmigrationservice::state::mapper_segment_artifact_bucket;

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const LIST_EXECUTIONS: &str = "network-migration/ListNetworkMigrationExecutions";
const START_MAPPING: &str = "network-migration/StartNetworkMigrationMapping";
const LIST_SEGMENTS: &str = "network-migration/ListNetworkMigrationMapperSegments";

/// The status `StartNetworkMigrationMapping` answers its success with.
const START_MAPPING_SUCCESS: u16 = 201;

/// The source network's own inbound block the definitions below name: the block a construct
/// covers while the plan maps no other for it.
const INBOUND_CIDR: &str = "10.0.0.0/16";

/// The one `EncryptionAlgorithm` the model declares. Source:
/// `smithy_query(query="shape",shape="EncryptionAlgorithm")` → `values` (`SHA256`).
const CHECKSUM_ALGORITHM: &str = "SHA256";

/// How many characters the model's `Hash` carries (@length 32..32, @pattern
/// `^[A-Za-z0-9+/=]{32}$`).
const HASH_LENGTH: usize = 32;

/// How many leading digest bytes those 32 base64 characters carry: base64 renders 3 bytes as
/// 4 characters.
const HASH_BYTES: usize = 24;

/// A `CreateNetworkMigrationDefinition` body naming one source configuration per entry of
/// `exports` — each the name of the source export object the definition points the mapping
/// at — and the CIDR mappings `mappings` names.
fn definition_request(name: &str, exports: &[&str], mappings: &[(&str, &str)]) -> Value {
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": BUCKET,
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {
            "topology": "HUB_AND_SPOKE",
            "inboundCidr": INBOUND_CIDR,
        },
        "sourceConfigurations": exports
            .iter()
            .map(|export| json!({
                // One of the `SourceEnvironment` values the model declares
                // (`smithy_query(query="shape",shape="SourceEnvironment")`), and one that
                // describes an inventory of workloads rather than an appliance.
                "sourceEnvironment": "NSX",
                "sourceS3Configuration": {
                    "s3Bucket": BUCKET,
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                    "s3Key": format!("exports/{export}.json"),
                },
            }))
            .collect::<Vec<Value>>(),
    });
    if !mappings.is_empty() {
        // The service accepts `cidrMappings` only on a plan that uses an existing VPC
        // (`crate::state` words that refusal), so a plan that maps blocks names that
        // strategy.
        request["vpcProvisioningStrategy"] = json!("USE_EXISTING");
        request["cidrMappings"] = json!(mappings
            .iter()
            .map(|(original, updated)| json!({
                "originalCidr": original,
                "updatedCidr": updated,
            }))
            .collect::<Vec<Value>>());
    }
    request
}

/// A definition and the execution its create stages, with its mapping run carried to the
/// instant the clock owes its completion at: the ids of the definition and of that
/// execution.
async fn mapped_run(
    emulator: &Imports,
    case: &str,
    request: &Value,
) -> (String, String) {
    let (status, created) = emulator.call(CREATE_DEFINITION, request).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    let definition_id = member(case, &created, "networkMigrationDefinitionID").to_string();

    let (status, listed) = emulator
        .call(
            LIST_EXECUTIONS,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationExecutions expected 200, got {status} with \
         {listed:?}"
    );
    let executions = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {listed:?}"));
    assert_eq!(
        executions.len(),
        1,
        "case {case:?}: a created definition is staged exactly one execution, got \
         {executions:?}"
    );
    let execution_id = member(case, &executions[0], "networkMigrationExecutionID").to_string();

    let (status, started) = emulator
        .call(
            START_MAPPING,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
         {status} with {started:?}"
    );
    let job_id = member(case, &started, "jobID").to_string();

    // Carry the run's stored instants into the past, so what the clock owes at them is
    // already due and the run has translated what it translated.
    let store = emulator.store();
    let mut guard = store.lock();
    let instant = SystemTime::now() - Duration::from_secs(1);
    guard
        .network_migration_mapping_jobs
        .get_mut(&job_id)
        .unwrap_or_else(|| panic!("case {case:?}: the started mapping run is in the store"))
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(&execution_id) {
        execution.work_due_at = Some(instant);
    }
    drop(guard);

    (definition_id, execution_id)
}

/// The segments `ListNetworkMigrationMapperSegments` reports for one execution.
async fn segments(
    emulator: &Imports,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            LIST_SEGMENTS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationMapperSegments expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

fn member<'a>(case: &str, value: &'a Value, name: &str) -> &'a str {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {value:?}"))
}

/// The hash a client verifies `stored` with: the 32 characters of the base64 alphabet the
/// model's `Hash` carries, of the SHA-256 digest of those bytes. Computed here from what the
/// object store served, independently of how the service computed what it reported.
fn verification_hash(stored: &[u8]) -> String {
    use ::sha2::Digest as _;
    let digest = ::sha2::Sha256::digest(stored);
    ::aws_smithy_types::base64::encode(&digest[..HASH_BYTES])
}

/// RULE: a mapped segment carries the name and description of the construct it was
/// translated from, and the location and checksum of the artifact the object store took for
/// it — the object at that location hashing to that checksum.
///
/// The rows span what the rule generalises over: how many constructs the plan maps, whether
/// the plan maps a block for a construct or leaves it the source network's own, and how the
/// construct is named.
#[tokio::test]
async fn a_mapped_segment_reports_its_construct_and_the_artifact_that_was_stored() {
    /// One row: the case, the source exports the definition names, the blocks its plan maps,
    /// and the segment names the run must answer.
    type Row = (
        &'static str,
        &'static [&'static str],
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
    );

    let rows: [Row; 4] = [
        (
            "one construct, the plan maps the block it covers",
            &["dvs-edge"],
            &[("10.52.0.0/18", "10.60.0.0/18")],
            &["dvs-edge-10.52.0.0/18"],
        ),
        (
            "one construct, the plan maps no block for it",
            &["core-switch"],
            &[],
            &["core-switch-10.0.0.0/16"],
        ),
        (
            "two constructs, a block mapped for each",
            &["edge-transit", "inspection-vpc"],
            &[("10.52.0.0/18", "10.60.0.0/18"), ("10.53.0.0/18", "10.61.0.0/18")],
            &["edge-transit-10.52.0.0/18", "inspection-vpc-10.53.0.0/18"],
        ),
        (
            "a construct named with the spaces the pattern admits",
            &["dvs edge"],
            &[("192.168.0.0/16", "10.62.0.0/16")],
            &["dvs edge-192.168.0.0/16"],
        ),
    ];

    for (case, exports, mappings, expected_names) in rows {
        let emulator = Imports::new().await;
        let request = definition_request("mapper-artifact-plan", exports, mappings);
        let (definition_id, execution_id) = mapped_run(&emulator, case, &request).await;
        // The bucket this service holds its segment artifacts in, which the run creates in
        // the object store the first time it has one to store.
        let artifact_bucket = mapper_segment_artifact_bucket(EMULATOR_ACCOUNT, REGION);

        let listed = segments(&emulator, case, &definition_id, &execution_id).await;
        assert_eq!(
            listed
                .iter()
                .map(|item| member(case, item, "name").to_string())
                .collect::<Vec<String>>(),
            expected_names
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: every segment must be named after the construct it was \
             translated from, got {listed:?}"
        );

        for (item, construct) in listed.iter().zip(exports.iter()) {
            assert_eq!(
                member(case, item, "description"),
                format!("Generated using: {construct}"),
                "case {case:?}: the description must say which construct the segment was \
                 generated using, got {item:?}"
            );
            assert!(
                item["targetAccount"].is_null(),
                "case {case:?}: a segment of a plan with no cross-account target names no \
                 targetAccount, got {item:?}"
            );

            let location = &item["outputS3Configuration"];
            assert_eq!(
                (
                    location["s3Bucket"].as_str(),
                    location["s3BucketOwner"].as_str(),
                ),
                (Some(artifact_bucket.as_str()), Some(EMULATOR_ACCOUNT)),
                "case {case:?}: the artifact location must name the bucket this service \
                 holds its segment artifacts in and its owner, got {item:?}"
            );
            let key = member(case, location, "s3Key").to_string();

            // The artifact is read back out of the object store itself: a location is a
            // claim about what Amazon S3 holds, so what Amazon S3 serves decides it.
            let (status, served) = emulator.object_in(&artifact_bucket, &key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject s3://{artifact_bucket}/{key} expected 200, got \
                 {status} with {served:?}"
            );
            let artifact: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
                panic!("case {case:?}: the artifact is no JSON document ({error}): {served:?}")
            });
            assert_eq!(
                (
                    artifact["segmentID"].as_str(),
                    artifact["name"].as_str(),
                    artifact["description"].as_str(),
                ),
                (
                    item["segmentID"].as_str(),
                    item["name"].as_str(),
                    item["description"].as_str(),
                ),
                "case {case:?}: the stored artifact must be the segment the listing reports, \
                 got {artifact:?}"
            );

            let checksum = &item["checksum"];
            assert_eq!(
                checksum["encryptionAlgorithm"].as_str(),
                Some(CHECKSUM_ALGORITHM),
                "case {case:?}: the checksum must name the algorithm the model declares, got \
                 {item:?}"
            );
            let hash = member(case, checksum, "hash").to_string();
            assert_eq!(
                hash.chars().count(),
                HASH_LENGTH,
                "case {case:?}: expected the modelled {HASH_LENGTH}-character hash, got \
                 {hash:?}"
            );
            assert_eq!(
                hash,
                verification_hash(served.as_bytes()),
                "case {case:?}: the checksum must verify the bytes the store serves at \
                 s3://{artifact_bucket}/{key}, got {hash:?}"
            );
        }

        // The bucket the DEFINITION names is the caller's: this stage's artifacts are not
        // written into it, so a caller that empties what it put there can remove it.
        let artifact_key = member(case, &listed[0]["outputS3Configuration"], "s3Key").to_string();
        let (status, served) = emulator.object(&artifact_key).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the bucket the definition names must hold no artifact of this \
             service's, got {status} with {served:?}"
        );
    }
}
