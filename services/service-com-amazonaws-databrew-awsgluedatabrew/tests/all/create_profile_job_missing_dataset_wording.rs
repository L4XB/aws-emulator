// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` `CreateProfileJob` refuses a missing dataset with.
//!
//! The rule pinned here: DataBrew words a not-found refusal in the form the refusal SITE
//! states — the resource kind's own form at every site that shares it, and the site's own
//! form at the few that differ — so a profile-job create over a dataset this account holds
//! nothing under answers `Dataset <DatasetName> wasn't found`: the kind sentence with the
//! name the request carried and NO terminating period, where a dataset's own lookups end
//! in one.
//!
//! `CreateProfileJob` models `ResourceNotFoundException` as a 404 client error
//! (`smithy_query(query="operation", operation="CreateProfileJob")`), so the status and
//! the code are asserted on every row beside the message: the wording is only half of what
//! a client matches on.
//!
//! The table spans the forms a dataset name takes — the modelled length bound at both ends
//! (`smithy_query(query="shape", shape="DatasetName")`: `len 1..255`), a name carrying a
//! space, and a name a dataset create would refuse for its characters, which a lookup
//! still simply misses — because the message's variable part is the request's own name and
//! nothing else.
//!
//! Two further cases keep the rule SITE-scoped rather than kind-wide: the dataset's own
//! lookups and the other sites that resolve a dataset keep the sentences they state
//! (`tests/all/resource_not_found_message.rs`, `tests/all/ruleset_lifecycle.rs`), and the
//! same create served over an EXISTING dataset is not refused at all.

use serde_json::{json, Value};

use crate::databrew_harness::{create_dataset, label, s3_input, Emulator, Reply, ARN_PREFIX};

/// The `RoleArn` `CreateProfileJob` requires. The role itself is not what these cases are
/// about: every row below is refused by (or passes) the dataset lookup.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew";

/// One request: its method, its URI and the body it carries.
type Request = (&'static str, String, Option<Value>);

/// One refusal site: the case it is named by, the request that reaches it, and the
/// sentence that site states about a dataset it could not resolve.
type Site = (&'static str, Request, String);

/// `CreateProfileJob`: `POST /profileJobs` (model: `smithy_query(query="operation",
/// operation="CreateProfileJob")`), carrying the members the create requires.
async fn create_profile_job(emulator: &Emulator, name: &str, dataset: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/profileJobs",
            Some(json!({
                "Name": name,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": {"Bucket": "brew-bucket", "Key": "profile/"},
            })),
        )
        .await
}

/// The sentence this site states about a dataset it could not resolve: the kind, the name
/// the request carried, and the predicate — without a terminating period.
fn expected_missing_dataset_message(dataset: &str) -> String {
    format!("Dataset {dataset} wasn't found")
}

/// Every form of dataset name the rule must carry through to the message: the modelled
/// length bound at both ends, a name with a space in it, and a name a dataset create would
/// refuse for its characters.
fn dataset_name_forms() -> Vec<(String, String)> {
    vec![
        ("a plain name".to_string(), "never-made".to_string()),
        (
            "digits and hyphens".to_string(),
            "brew-2026-07-x9".to_string(),
        ),
        (
            "one character, the modelled minimum".to_string(),
            "x".to_string(),
        ),
        (
            "255 characters, the modelled maximum".to_string(),
            "n".repeat(255),
        ),
        (
            "a name carrying a space".to_string(),
            "an absent dataset".to_string(),
        ),
        (
            "characters a dataset create would refuse, so nothing can hold it".to_string(),
            "bad_name".to_string(),
        ),
    ]
}

/// A profile job created over a dataset nobody holds is refused 404
/// `ResourceNotFoundException` whose message names the dataset the request asked for, in
/// this site's wording.
#[tokio::test]
async fn a_profile_job_over_an_absent_dataset_names_it_without_a_terminating_period() {
    let emulator = Emulator::new();

    for (form, dataset) in dataset_name_forms() {
        let case = format!("CreateProfileJob / {form}");
        let refused = create_profile_job(&emulator, "awaiting-its-dataset", &dataset).await;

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
        let expected = expected_missing_dataset_message(&dataset);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
        assert!(
            !refused.error_message().ends_with('.'),
            "case {case:?}: expected no terminating period, got {:?}",
            refused.error_message()
        );
    }
}

/// The refused creates store NOTHING: the name each row asked for is still free, so the
/// refusal really is about the dataset rather than about the job.
#[tokio::test]
async fn a_refused_profile_job_create_leaves_its_name_free() {
    let emulator = Emulator::new();
    let job = "awaiting-its-dataset";

    for (form, dataset) in dataset_name_forms() {
        let case = format!("CreateProfileJob / {form}");
        let refused = create_profile_job(&emulator, job, &dataset).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404, got {} {:?}",
            refused.status, refused.body
        );
    }

    let created_dataset = create_dataset(&emulator, "orders", s3_input("orders.csv")).await;
    assert_eq!(
        created_dataset.status, 200,
        "the dataset the job profiles must be created, got {} {:?}",
        created_dataset.status, created_dataset.body
    );

    let created = create_profile_job(&emulator, job, "orders").await;
    assert_eq!(
        (created.status, created.text("Name")),
        (200, job.to_string()),
        "the create over an existing dataset must be served, got {} {:?}",
        created.status,
        created.body
    );

    // Read the job back through `DescribeJob` to prove the create that was served stored
    // the record every job lookup resolves, and the dataset it profiles.
    let described = emulator
        .call("GET", &format!("/jobs/{}", label(job)), None)
        .await;
    assert_eq!(
        (
            described.status,
            described.text("Name"),
            described.text("DatasetName"),
            described.text("Type"),
        ),
        (
            200,
            job.to_string(),
            "orders".to_string(),
            "PROFILE".to_string(),
        ),
        "the stored profile job must report the dataset it profiles, got {} {:?}",
        described.status,
        described.body
    );
}

/// The wording belongs to the SITE: every other refusal about a missing dataset keeps the
/// sentence it states, so this site's form is not one the whole service moved to.
#[tokio::test]
async fn the_other_sites_that_resolve_a_dataset_keep_their_own_sentences() {
    let emulator = Emulator::new();
    let ghost = "ghost-ds";

    let sites: [Site; 4] = [
        (
            "DescribeDataset",
            ("GET", format!("/datasets/{ghost}"), None),
            format!("Dataset {ghost} wasn't found."),
        ),
        (
            "DeleteDataset",
            ("DELETE", format!("/datasets/{ghost}"), None),
            format!("Dataset {ghost} wasn't found."),
        ),
        (
            "CreateRecipeJob over an absent dataset",
            (
                "POST",
                "/recipeJobs".to_string(),
                Some(json!({
                    "Name": "recipe-awaiting-its-dataset",
                    "RoleArn": ROLE_ARN,
                    "DatasetName": ghost,
                    "Outputs": [{"Location": {"Bucket": "brew-bucket", "Key": "out/"}}],
                })),
            ),
            format!("Dataset {ghost} wasn't found."),
        ),
        (
            "CreateRuleset over an absent dataset",
            (
                "POST",
                "/rulesets".to_string(),
                Some(json!({
                    "Name": "ruleset-awaiting-its-dataset",
                    "TargetArn": format!("{ARN_PREFIX}dataset/{ghost}"),
                    "Rules": [{
                        "Name": "amount is positive",
                        "CheckExpression": ":col1 > :val1",
                        "SubstitutionMap": {":col1": "`amount`", ":val1": "0"},
                    }],
                })),
            ),
            format!("Dataset {ghost} was not found"),
        ),
    ];

    for (case, (method, uri, body), expected) in sites {
        let refused = emulator.call(method, &uri, body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}
