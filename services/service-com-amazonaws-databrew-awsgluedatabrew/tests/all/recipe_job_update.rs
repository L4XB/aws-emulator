// SPDX-License-Identifier: CC0-1.0

//! What `UpdateRecipeJob` writes, and what the next RUN of the updated job then does.
//!
//! THE RULE: `UpdateRecipeJob` "modifies the definition of an existing DataBrew recipe job"
//! as a PUT carrying that whole definition
//! (`smithy_query(query="operation", operation="UpdateRecipeJob")` — `PUT
//! /recipeJobs/{Name}`, `RoleArn`/`MaxCapacity`/`MaxRetries`/`Timeout` required and the
//! three output lists optional), so every definition member is REPLACED by what the request
//! carries, an optional member it omits is cleared, the members it does not carry are left
//! alone, and the job's last-modified pair is stamped — and a later read of the job, and the
//! next run of it, serve exactly what the update wrote. A name under which the account holds
//! no RECIPE job resolves nothing, and an update that would leave the job with nowhere to
//! write is refused, exactly as the create of such a job is.
//!
//! The rows differ along what the rule generalises over: which members the update carries
//! and which it leaves out, how many outputs it selects and of which KIND (Amazon S3, Glue
//! Data Catalog), where they point, the capacity/retries/timeout it asks for, and the
//! encryption and logging it applies.
//!
//! The run cases are driven end to end with the emulator's own Amazon S3 and IAM mounted
//! beside this service on one engine — what `core/router` assembles — so the object the run
//! writes is read back out of the service that owns objects.

use serde_json::{json, Value};

use crate::databrew_harness::{
    label, poll_until_terminal, Emulator, CALLER_PRINCIPAL, ROLE_ARN,
};

/// The bucket the run cases stage their dataset in and write their output to.
const BUCKET: &str = "brew-update";

/// The key the staged dataset object lives under.
const INPUT_KEY: &str = "in/people.csv";

/// The dataset the runs below read: a header and three rows.
const INPUT_CSV: &str = "name,status,size\nhalyard,Active,2\nboom,Inactive,5\ngaff,Active,7\n";

/// The `MaxCapacity` a job carries when the request asks for none — "the maximum number of
/// nodes that DataBrew can consume when the job processes data"
/// (`smithy_query(query="operation", operation="UpdateRecipeJob")`, whose wire default is
/// 0), which is not a number of nodes a job can run on, so the service fills in its own.
const DEFAULT_MAX_CAPACITY: i64 = 5;

/// The header Amazon S3 serves an object's server-side encryption on, and the one it serves
/// the KMS key an SSE-KMS object is sealed under on
/// (`smithy_query(query="operation", operation="HeadObject",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// binds `ServerSideEncryption` and `SSEKMSKeyId` as exactly these).
const SSE_HEADER: &str = "x-amz-server-side-encryption";
/// See [`SSE_HEADER`].
const SSE_KMS_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// `POST /recipeJobs` — `CreateRecipeJob`.
async fn create_recipe_job(emulator: &Emulator, body: Value) -> crate::databrew_harness::Reply {
    emulator.call("POST", "/recipeJobs", Some(body)).await
}

/// `PUT /recipeJobs/{Name}` — `UpdateRecipeJob`.
async fn update_recipe_job(
    emulator: &Emulator,
    name: &str,
    body: Value,
) -> crate::databrew_harness::Reply {
    emulator
        .call("PUT", &format!("/recipeJobs/{}", label(name)), Some(body))
        .await
}

/// `GET /jobs/{Name}` — `DescribeJob`, the read every case round-trips the update through.
async fn describe_job(emulator: &Emulator, name: &str) -> crate::databrew_harness::Reply {
    emulator
        .call("GET", &format!("/jobs/{}", label(name)), None)
        .await
}

/// The dataset every case's job reads, created in `emulator`.
async fn given_dataset(emulator: &Emulator, name: &str) {
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": name,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": INPUT_KEY}},
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset {name:?} must be created, got {} {:?}",
        created.status, created.body
    );
}

/// One row: the job the update modifies, the members the update carries beside the required
/// `RoleArn`, the members a read must then report, and the members the update left out that
/// the read must no longer report at all.
struct Case {
    case: &'static str,
    name: &'static str,
    /// The members the CREATE carries beside the job's name, dataset and role.
    created_with: Value,
    /// The members the UPDATE carries beside `RoleArn`.
    asked: Value,
    /// The members a read must report after the update.
    reported: Value,
    /// The members the created job reported that the update must have CLEARED.
    cleared: &'static [&'static str],
}

/// The role the updates below name, which is a different one from the created job's, so a
/// read proves the update replaced it.
const UPDATED_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew-updated";

#[tokio::test]
async fn an_update_replaces_the_whole_definition_it_carries_and_clears_what_it_leaves_out() {
    let cases = [
        Case {
            case: "one Amazon S3 output moved, every optional member dropped",
            name: "update-one",
            created_with: json!({
                "Outputs": [{
                    "Format": "CSV",
                    "Location": {"Bucket": BUCKET, "Key": "first/"},
                    "Overwrite": true,
                }],
                "EncryptionMode": "SSE-S3",
                "LogSubscription": "ENABLE",
                "MaxCapacity": 7,
                "MaxRetries": 3,
                "Timeout": 90,
            }),
            asked: json!({
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "moved/"}}],
            }),
            reported: json!({
                "MaxCapacity": DEFAULT_MAX_CAPACITY,
                "MaxRetries": 0,
                "Timeout": 0,
            }),
            cleared: &["EncryptionMode", "LogSubscription"],
        },
        Case {
            case: "two outputs, a KMS key and a capacity of its own",
            name: "update-two",
            created_with: json!({
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "first/"}}],
                "MaxCapacity": 2,
            }),
            asked: json!({
                "Outputs": [
                    {"Format": "CSV", "Location": {"Bucket": BUCKET, "Key": "a/"}},
                    {"Format": "JSON", "Location": {"Bucket": BUCKET, "Key": "b/"}},
                ],
                "EncryptionMode": "SSE-KMS",
                "EncryptionKeyArn": "arn:aws:kms:us-east-1:000000000000:key/brew-key",
                "LogSubscription": "DISABLE",
                "MaxCapacity": 11,
                "MaxRetries": 2,
                "Timeout": 45,
            }),
            reported: json!({
                "EncryptionMode": "SSE-KMS",
                "EncryptionKeyArn": "arn:aws:kms:us-east-1:000000000000:key/brew-key",
                "LogSubscription": "DISABLE",
                "MaxCapacity": 11,
                "MaxRetries": 2,
                "Timeout": 45,
            }),
            cleared: &[],
        },
        Case {
            case: "the output moved to another account's bucket",
            name: "update-three",
            created_with: json!({
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "first/"}}],
                "Timeout": 10,
            }),
            asked: json!({
                "Outputs": [{
                    "Location": {
                        "Bucket": BUCKET,
                        "Key": "deep/nested/",
                        "BucketOwner": "111122223333",
                    },
                }],
                "Timeout": 10,
            }),
            reported: json!({"Timeout": 10}),
            cleared: &[],
        },
        Case {
            case: "an Amazon S3 output replaced by a Glue Data Catalog one",
            name: "update-four",
            created_with: json!({
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "first/"}}],
            }),
            asked: json!({
                "DataCatalogOutputs": [{
                    "DatabaseName": "brewdb",
                    "TableName": "brewtable",
                }],
            }),
            reported: json!({
                "DataCatalogOutputs": [{
                    "DatabaseName": "brewdb",
                    "TableName": "brewtable",
                    // "A value that, if true, means that any data in the location specified
                    // for output is overwritten with new output"
                    // (`smithy_query(query="shape", shape="DataCatalogOutput")`, whose
                    // `Overwrite` carries a wire default of false).
                    "Overwrite": false,
                }],
            }),
            cleared: &["Outputs"],
        },
    ];

    for case in &cases {
        let label_of_case = case.case;
        let name = case.name;
        let emulator = Emulator::new();
        given_dataset(&emulator, "update-ds").await;

        let mut create = json!({
            "Name": name,
            "DatasetName": "update-ds",
            "RoleArn": ROLE_ARN,
            "RecipeReference": {"Name": "update-rc", "RecipeVersion": "1.0"},
            "Tags": {"team": "brew"},
        });
        for (member, value) in case
            .created_with
            .as_object()
            .expect("the created members are an object")
        {
            create[member] = value.clone();
        }
        assert_eq!(
            create_recipe_job(&emulator, create).await.status,
            200,
            "case {label_of_case:?}: the recipe job the update modifies must be created"
        );

        let before = describe_job(&emulator, name).await;
        for member in case.cleared {
            assert!(
                !before.is_absent(member),
                "case {label_of_case:?}: the created job must report {member} before the \
                 update, got {:?}",
                before.body
            );
        }
        assert!(
            before.is_absent("LastModifiedDate"),
            "case {label_of_case:?}: a created job reports no LastModifiedDate, got {:?}",
            before.body["LastModifiedDate"]
        );

        let mut update = json!({"RoleArn": UPDATED_ROLE_ARN});
        for (member, value) in case.asked.as_object().expect("the asked members are an object") {
            update[member] = value.clone();
        }
        let updated = update_recipe_job(&emulator, name, update).await;
        assert_eq!(
            updated.status, 200,
            "case {label_of_case:?}: expected UpdateRecipeJob to answer 200, got {} {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.text("Name"),
            name,
            "case {label_of_case:?}: UpdateRecipeJob must echo the job it modified, got {:?}",
            updated.body
        );

        let after = describe_job(&emulator, name).await;
        assert_eq!(
            after.status, 200,
            "case {label_of_case:?}: expected DescribeJob to answer 200, got {} {:?}",
            after.status, after.body
        );
        for (member, expected) in case
            .reported
            .as_object()
            .expect("the reported members are an object")
        {
            assert_eq!(
                &after.body[member], expected,
                "case {label_of_case:?}: expected {member} {expected:?} after the update, got \
                 {:?}",
                after.body[member]
            );
        }
        for member in case.cleared {
            assert!(
                after.is_absent(member),
                "case {label_of_case:?}: an update that carried no {member} must clear it, got \
                 {:?}",
                after.body[member]
            );
        }
        // Where the update selected Amazon S3 outputs, the job reports exactly those
        // locations, each recorded the way every stored output is (the account that owns
        // the destination bucket filled in where the request named none).
        if let Some(asked_outputs) = case.asked["Outputs"].as_array() {
            let reported = after.body["Outputs"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                reported.len(),
                asked_outputs.len(),
                "case {label_of_case:?}: expected {} output(s) after the update, got {:?}",
                asked_outputs.len(),
                after.body["Outputs"]
            );
            for (index, asked) in asked_outputs.iter().enumerate() {
                assert_eq!(
                    reported[index]["Location"]["Key"], asked["Location"]["Key"],
                    "case {label_of_case:?}: output {index} must point where the update sent \
                     it, got {:?}",
                    reported[index]["Location"]
                );
                let owner = asked["Location"]["BucketOwner"]
                    .as_str()
                    .unwrap_or("000000000000");
                assert_eq!(
                    reported[index]["Location"]["BucketOwner"],
                    json!(owner),
                    "case {label_of_case:?}: output {index} must record the bucket's owner, got \
                     {:?}",
                    reported[index]["Location"]
                );
            }
        }
        // The role the job runs as is the one the update named.
        assert_eq!(
            after.text("RoleArn"),
            UPDATED_ROLE_ARN,
            "case {label_of_case:?}: expected the updated RoleArn, got {:?}",
            after.body["RoleArn"]
        );
        // The members an update does not carry are not an update's to change.
        for member in [
            "Name",
            "Type",
            "DatasetName",
            "RecipeReference",
            "ResourceArn",
            "CreateDate",
            "CreatedBy",
            "Tags",
        ] {
            assert_eq!(
                after.member(member),
                before.member(member),
                "case {label_of_case:?}: {member} must not change across an update, got {:?}",
                after.body[member]
            );
        }
        assert_eq!(
            after.text("Type"),
            "RECIPE",
            "case {label_of_case:?}: the updated job is still a recipe job, got {:?}",
            after.body
        );
        // The modification is recorded: both halves of the last-modified pair.
        assert!(
            after.body["LastModifiedDate"].as_f64().unwrap_or_default() > 0.0,
            "case {label_of_case:?}: expected a LastModifiedDate after the update, got {:?}",
            after.body["LastModifiedDate"]
        );
        assert_eq!(
            after.text("LastModifiedBy"),
            CALLER_PRINCIPAL,
            "case {label_of_case:?}: expected the caller as LastModifiedBy, got {:?}",
            after.body["LastModifiedBy"]
        );
    }
}

/// An update that would leave the job with nowhere to write is refused and writes nothing —
/// the rule the create of such a job is refused by, asked of the update too.
#[tokio::test]
async fn an_update_that_selects_no_output_is_refused_and_leaves_the_job_as_it_was() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "no-output-ds").await;
    assert_eq!(
        create_recipe_job(
            &emulator,
            json!({
                "Name": "no-output-update",
                "DatasetName": "no-output-ds",
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "held/"}}],
            }),
        )
        .await
        .status,
        200,
        "the job the refused updates address must be created"
    );

    // A list carrying no entry selects no output exactly as an absent one does, so neither
    // is written — the empty one against the modelled `len 1..` on the list itself, the
    // absent one against the service's own rule, which is the only one a request can reach.
    for (case, body, expected_message) in [
        (
            "no output list at all",
            json!({"RoleArn": ROLE_ARN}),
            "No outputs were selected for this job.",
        ),
        (
            "an empty output list",
            json!({"RoleArn": ROLE_ARN, "Outputs": []}),
            "Member must have length greater than or equal to 1",
        ),
        (
            "an empty Glue Data Catalog output list",
            json!({"RoleArn": ROLE_ARN, "DataCatalogOutputs": []}),
            "Member must have length greater than or equal to 1",
        ),
    ] {
        let refused = update_recipe_job(&emulator, "no-output-update", body).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert!(
            refused.error_message().contains(expected_message),
            "case {case:?}: expected the refusal to state {expected_message:?}, got {:?}",
            refused.error_message()
        );
        let held = describe_job(&emulator, "no-output-update").await;
        assert_eq!(
            held.body["Outputs"][0]["Location"]["Key"],
            json!("held/"),
            "case {case:?}: a refused update must leave the job's output where it was, got {:?}",
            held.body["Outputs"]
        );
    }
}

/// An update that resolves no RECIPE job of the account modifies nothing: the operation
/// addresses "an existing DataBrew recipe job" at `PUT /recipeJobs/{Name}`, so a name
/// holding no recipe job — none at all, or a job of the other type — resolves nothing here.
#[tokio::test]
async fn an_update_of_a_recipe_job_that_resolves_nothing_writes_nothing() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "resolves-ds").await;
    assert_eq!(
        emulator
            .call(
                "POST",
                "/profileJobs",
                Some(json!({
                    "Name": "profile-held-name",
                    "DatasetName": "resolves-ds",
                    "RoleArn": ROLE_ARN,
                    "OutputLocation": {"Bucket": BUCKET, "Key": "profile/"},
                })),
            )
            .await
            .status,
        200,
        "the profile job the update must not modify has to be created"
    );

    let update = json!({
        "RoleArn": UPDATED_ROLE_ARN,
        "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "elsewhere/"}}],
        "Timeout": 30,
    });
    for (case, name) in [
        ("a name no job holds", "absent-recipe-job"),
        ("a name a PROFILE job holds", "profile-held-name"),
    ] {
        let refused = update_recipe_job(&emulator, name, update.clone()).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            refused.error_type
        );
    }

    // The refusal wrote nothing: no job was minted under the absent name, and the profile
    // job still reports the definition its own create stored.
    let absent = describe_job(&emulator, "absent-recipe-job").await;
    assert_eq!(
        absent.status, 404,
        "case \"a name no job holds\": a refused update must mint no job, got {} {:?}",
        absent.status, absent.body
    );
    let held = describe_job(&emulator, "profile-held-name").await;
    assert_eq!(
        held.text("Type"),
        "PROFILE",
        "case \"a name a PROFILE job holds\": the job type must not change, got {:?}",
        held.body
    );
    assert_eq!(
        held.text("RoleArn"),
        ROLE_ARN,
        "case \"a name a PROFILE job holds\": the refused update must not replace the role, got \
         {:?}",
        held.body["RoleArn"]
    );
    assert_eq!(
        held.body["Outputs"][0]["Location"]["Key"],
        json!("profile/"),
        "case \"a name a PROFILE job holds\": the refused update must not move the output, got \
         {:?}",
        held.body["Outputs"]
    );
}

/// The next RUN of an updated job writes where the update pointed it, sealed the way the
/// update asked: a job's output configuration and its encryption are what its runs write
/// with, so replacing either redirects or re-seals the objects of every later run.
///
/// The encryption row here is the Amazon S3 managed one; the KMS one seals its data key
/// under a key KMS holds, which this crate's suites mount no KMS to hold, and the mapping
/// of every modelled mode onto what a write asks for is pinned where it is made
/// (`crate::state::job_execution`'s own unit test).
#[tokio::test]
async fn the_next_run_writes_where_the_update_pointed_it_and_seals_it_as_the_update_asked() {
    // Each row: the output the update selects and the encryption it asks for, and what
    // Amazon S3 must then report about the object the next run wrote — the algorithm, and
    // the key an SSE-KMS write names ("SSE-KMS - Server-side encryption with keys managed by
    // KMS. SSE-S3 - Server-side encryption with keys managed by Amazon S3", the two values
    // of `smithy_query(query="shape", shape="EncryptionMode")`).
    let cases = [
        (
            "a CSV output under a bare prefix, sealed under Amazon S3 managed keys",
            "run-sse-s3",
            "CSV",
            "after/",
            json!({"EncryptionMode": "SSE-S3"}),
            Some("AES256"),
            None,
        ),
        (
            "a JSON output under a nested prefix, the job asking for no encryption",
            "run-no-sse",
            "JSON",
            "after/deep/nested/",
            json!({}),
            // A write that names no encryption of its own is stored under whatever the
            // object store applies to such a write, which is the store's business rather
            // than the job's.
            Some("AES256"),
            None,
        ),
    ];

    for (case, job, format, prefix, encryption, expected_algorithm, expected_key) in cases {
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        emulator.given_object(BUCKET, INPUT_KEY, INPUT_CSV).await;
        given_dataset(&emulator, "run-ds").await;
        assert_eq!(
            create_recipe_job(
                &emulator,
                json!({
                    "Name": job,
                    "DatasetName": "run-ds",
                    "RoleArn": ROLE_ARN,
                    "Outputs": [{
                        "Format": "CSV",
                        "Location": {"Bucket": BUCKET, "Key": "before/"},
                        "Overwrite": true,
                    }],
                }),
            )
            .await
            .status,
            200,
            "case {case:?}: the job the update redirects must be created"
        );

        let mut update = json!({
            "RoleArn": ROLE_ARN,
            "Outputs": [{
                "Format": format,
                "Location": {"Bucket": BUCKET, "Key": prefix},
                "Overwrite": true,
            }],
        });
        for (member, value) in encryption.as_object().expect("the encryption is an object") {
            update[member] = value.clone();
        }
        let updated = update_recipe_job(&emulator, job, update).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected UpdateRecipeJob to answer 200, got {} {:?}",
            updated.status, updated.body
        );

        let started = emulator
            .call("POST", &format!("/jobs/{job}/startJobRun"), None)
            .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartJobRun must be served, got {} {:?}",
            started.status, started.body
        );
        let run_id = started.text("RunId");
        // A run's WORK proceeds off the request path, so what it wrote is read back once
        // the run reports the terminal state that work reached: the wait is for that
        // CONDITION, never for a span.
        let finished =
            poll_until_terminal(&emulator, &format!("/jobs/{job}/jobRun/{run_id}")).await;
        assert_eq!(
            finished.text("State"),
            "SUCCEEDED",
            "case {case:?}: the run must succeed, got {:?}",
            finished.body
        );

        // Nothing was written where the job used to point, and the object is under the
        // prefix the update named.
        assert!(
            emulator.keys_under(BUCKET, "before/").await.is_empty(),
            "case {case:?}: the run must write nothing under the prefix the update replaced"
        );
        let written = emulator.keys_under(BUCKET, prefix).await;
        assert_eq!(
            written.len(),
            1,
            "case {case:?}: expected one part file under the updated prefix, got {written:?}"
        );

        let object = emulator
            .s3_with("GET", &format!("/{BUCKET}/{}", written[0]), &[], &[])
            .await;
        assert_eq!(
            object.status, 200,
            "case {case:?}: the written object must be readable, got {} {}",
            object.status,
            object.text()
        );
        assert_eq!(
            object.header(SSE_HEADER).as_deref(),
            expected_algorithm,
            "case {case:?}: expected the object sealed as {expected_algorithm:?}, got {:?}",
            object.header(SSE_HEADER)
        );
        assert_eq!(
            object.header(SSE_KMS_KEY_HEADER).as_deref(),
            expected_key,
            "case {case:?}: expected the object's key {expected_key:?}, got {:?}",
            object.header(SSE_KMS_KEY_HEADER)
        );
        assert!(
            object.text().contains("halyard"),
            "case {case:?}: the object must hold the transformed rows, got {:?}",
            object.text()
        );
    }
}
