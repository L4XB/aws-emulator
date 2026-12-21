// SPDX-License-Identifier: CC0-1.0

//! The tags a DataBrew resource carries, read back through `ListTagsForResource`, end to
//! end over HTTP.
//!
//! The rule under test: `ListTagsForResource` reports the tag map stored for the resource
//! its `ResourceArn` addresses — whichever KIND of DataBrew resource that ARN names — so
//! the set a create stored is the set the listing reports, and a resource carrying no tag
//! reports no `Tags` member at all (`TagMap` is `len 1..200`, from
//! `smithy_query(query="operation", operation="ListTagsForResource")` on this crate's
//! `smithy-model/`). The listing is a READ: a second call reports the same set.
//!
//! Two refusal classes keep that rule from over-reaching, and are asserted here too:
//!
//! * a `ResourceArn` that addresses no DataBrew resource at all — another vendor's ARN, a
//!   resource type DataBrew mints none of, an ARN with no name, a value that is no ARN —
//!   is a bad INPUT: HTTP 400 `ValidationException` naming the member, since there is no
//!   resource for a not-found to be about;
//! * an ARN that DOES address a DataBrew resource this account does not hold is HTTP 404
//!   `ResourceNotFoundException`, worded in the sentence DataBrew states a miss of that
//!   KIND with — including an ARN naming a stored resource of ANOTHER kind, which this
//!   account holds nothing of the addressed kind under.
//!
//! The tables span what the rule generalises over: every kind of resource a DataBrew ARN
//! addresses (dataset, job, project, recipe, ruleset, schedule), how many tags the
//! resource carries (none, one, several), what a tag's key and value hold (an empty value,
//! which `TagValue` admits at `len 0..256`, a space, non-ASCII text), and both resource
//! forms an ARN writes the `<type>/<name>` pair in.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is the HTTP status, the error code and the JSON body a
//! client sees.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::databrew_harness::{job_outputs, s3_input, Emulator, Reply, ARN_PREFIX, ROLE_ARN};

/// The request path the tagging operations bind: `/tags/{ResourceArn}`.
///
/// The label is NON-greedy, so the ARN travels as a single path segment and its `/`
/// separator is percent-encoded; the front door decodes the segment before the handler
/// sees it.
fn tags_path(arn: &str) -> String {
    format!("/tags/{}", arn.replace('/', "%2F"))
}

/// `ListTagsForResource`: `GET /tags/{ResourceArn}`, which carries no body.
async fn list_tags(emulator: &Emulator, arn: &str) -> Reply {
    emulator.call("GET", &tags_path(arn), None).await
}

/// The tags a reply reports, as a key-ordered map, so a case compares SETS rather than
/// JSON object order. An absent member is the empty map.
fn reported_tags(reply: &Reply) -> BTreeMap<String, String> {
    reply
        .member("Tags")
        .as_object()
        .map(|members| {
            members
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tag map a row asks for, as the set the listing must report.
fn expected_tags(tags: Option<&Value>) -> BTreeMap<String, String> {
    tags.and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every kind of resource a DataBrew ARN addresses, as the resource-TYPE token its ARN
/// carries and the sentence DataBrew words a miss of that kind with.
///
/// The not-found sentences are the forms this service states for each kind, pinned by its
/// own lookup suites (`resource_not_found_message.rs`, `schedule_refusal_wording.rs`,
/// `project_not_found_wording.rs`): the capitalised bare-kind sentence by default, the
/// definite article with the kind in lower case for a project, the kind sentence without
/// its period for a ruleset, and the bare predicate for a schedule.
const KINDS: [(&str, &str); 6] = [
    ("dataset", "Dataset {name} wasn't found."),
    ("job", "Job {name} wasn't found."),
    ("project", "The project {name} wasn't found."),
    ("recipe", "Recipe {name} wasn't found."),
    ("ruleset", "Ruleset {name} wasn't found"),
    ("schedule", "Schedule {name} not found"),
];

/// The ARN of a DataBrew resource of `kind` named `name`, in this account and Region.
fn resource_arn(kind: &str, name: &str) -> String {
    format!("{ARN_PREFIX}{kind}/{name}")
}

/// The sentence a miss of `kind`'s `name` is refused with.
fn not_found_message(kind: &str, name: &str) -> String {
    let (_, sentence) = KINDS
        .iter()
        .find(|(candidate, _)| *candidate == kind)
        .expect("the row names a kind of this table");
    sentence.replace("{name}", name)
}

/// The body a dataset create carries, with nothing but the members `CreateDataset`
/// requires.
fn dataset_body(name: &str) -> Value {
    json!({"Name": name, "Input": s3_input("orders.csv"), "Format": "CSV"})
}

/// The body a recipe create carries: a name and one step.
fn recipe_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Steps": [{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "dept"}}}],
    })
}

/// POST one create and assert it was served, so a case that reads tags back reads them off
/// a resource that really exists.
async fn create(emulator: &Emulator, uri: &str, body: Value) {
    let created = emulator.call("POST", uri, Some(body.clone())).await;
    assert_eq!(
        created.status, 200,
        "case {uri} {body}: the resource must be created first, got {} {:?}",
        created.status, created.body
    );
}

/// Create one resource of `kind` named `name`, carrying the tags the row asks for, and
/// answer its ARN.
///
/// A kind whose create resolves another resource gets that resource seeded first (a
/// project names a dataset and a recipe, a ruleset targets a dataset), so each row's
/// resource is genuinely stored rather than asserted about in the abstract.
async fn given_resource(
    emulator: &Emulator,
    kind: &str,
    name: &str,
    tags: Option<&Value>,
) -> String {
    let (uri, mut body) = match kind {
        "dataset" => ("/datasets", dataset_body(name)),
        "job" => (
            "/recipeJobs",
            json!({"Name": name, "RoleArn": ROLE_ARN, "Outputs": job_outputs("out/")}),
        ),
        "project" => {
            let dataset = format!("{name}-ds");
            let recipe = format!("{name}-rc");
            create(emulator, "/datasets", dataset_body(&dataset)).await;
            create(emulator, "/recipes", recipe_body(&recipe)).await;
            (
                "/projects",
                json!({
                    "Name": name,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                }),
            )
        }
        "recipe" => ("/recipes", recipe_body(name)),
        "ruleset" => {
            let dataset = format!("{name}-ds");
            create(emulator, "/datasets", dataset_body(&dataset)).await;
            (
                "/rulesets",
                json!({
                    "Name": name,
                    "TargetArn": resource_arn("dataset", &dataset),
                    "Rules": [{
                        "Name": "amount is positive",
                        "CheckExpression": ":col1 > :val1",
                        "SubstitutionMap": {":col1": "`amount`", ":val1": "0"},
                    }],
                }),
            )
        }
        "schedule" => (
            "/schedules",
            json!({"Name": name, "CronExpression": "cron(0 12 * * ? *)"}),
        ),
        other => panic!("the table names no kind {other:?}"),
    };
    if let Some(tags) = tags {
        body["Tags"] = tags.clone();
    }

    create(emulator, uri, body).await;
    resource_arn(kind, name)
}

/// The tag maps a create can carry, as the row's `Tags` member and nothing else: rows
/// differ along how many tags the resource carries and what a key and a value hold.
///
/// An empty value is admitted by `TagValue` (`len 0..256`) and a tag key by `TagKey`
/// (`len 1..128`), from `smithy_query(query="shape", shape="TagMap,TagKey,TagValue")`. An
/// EMPTY map is not a row: `TagMap` is `len 1..200`, so a request carrying one is refused
/// on the member before any handler runs.
fn tag_maps() -> Vec<(&'static str, Option<Value>)> {
    vec![
        ("no Tags member at all", None),
        ("one tag", Some(json!({"owner": "analytics"}))),
        (
            "several tags",
            Some(json!({"owner": "analytics", "env": "test", "cost-center": "4711"})),
        ),
        (
            "a tag whose value is empty, which TagValue admits",
            Some(json!({"draft": ""})),
        ),
        (
            "a key and a value holding a space and non-ASCII text",
            Some(json!({"owner name": "données brutes", "équipe": "données"})),
        ),
    ]
}

/// Every kind of DataBrew resource reports, through `ListTagsForResource`, exactly the tag
/// set its create stored — and a resource carrying no tag reports no `Tags` member at all.
///
/// The read is asked TWICE per row, because a read must not change what a later caller
/// sees.
#[tokio::test]
async fn list_tags_for_resource_reports_the_set_each_kind_was_created_with() {
    let emulator = Emulator::new();

    for (kind, _) in KINDS {
        for (index, (case, tags)) in tag_maps().into_iter().enumerate() {
            let name = format!("{kind}-{index}");
            let arn = given_resource(&emulator, kind, &name, tags.as_ref()).await;
            let expected = expected_tags(tags.as_ref());

            let listed = list_tags(&emulator, &arn).await;
            assert_eq!(
                listed.status, 200,
                "case {kind} / {case:?}: expected ListTagsForResource to answer 200 for \
                 {arn}, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                reported_tags(&listed),
                expected,
                "case {kind} / {case:?}: expected the stored tag set back, got {:?}",
                listed.body["Tags"]
            );
            assert_eq!(
                listed.is_absent("Tags"),
                expected.is_empty(),
                "case {kind} / {case:?}: a resource carrying no tag must report no Tags \
                 member, got {:?}",
                listed.body
            );

            let again = list_tags(&emulator, &arn).await;
            assert_eq!(
                reported_tags(&again),
                expected,
                "case {kind} / {case:?}: a second read must report the same set, got {:?}",
                again.body["Tags"]
            );
        }
    }
}

/// Both resource forms an ARN writes the `<type>/<name>` pair in address the same
/// resource: AWS writes a resource field as `<type>/<id>` and as `<type>:<id>`.
#[tokio::test]
async fn both_arn_resource_forms_address_the_same_resource() {
    let emulator = Emulator::new();
    let tags = json!({"owner": "analytics"});

    for (kind, _) in KINDS {
        let name = format!("{kind}-form");
        let slash_form = given_resource(&emulator, kind, &name, Some(&tags)).await;
        let colon_form = format!("{ARN_PREFIX}{kind}:{name}");

        for arn in [&slash_form, &colon_form] {
            let listed = list_tags(&emulator, arn).await;
            assert_eq!(
                listed.status, 200,
                "case {kind} / {arn}: expected ListTagsForResource to answer 200, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                reported_tags(&listed),
                expected_tags(Some(&tags)),
                "case {kind} / {arn}: expected the stored tag set back, got {:?}",
                listed.body["Tags"]
            );
        }
    }
}

/// An ARN that addresses a DataBrew resource this account does not hold is refused about
/// THAT resource: 404, `ResourceNotFoundException`, and the sentence DataBrew words a miss
/// of that kind with.
///
/// Each kind is asked for twice: once for a name nothing was created under, and once for
/// the name of a stored resource of ANOTHER kind, which this account holds nothing of the
/// addressed kind under.
#[tokio::test]
async fn an_arn_addressing_no_stored_resource_is_refused_about_that_resource() {
    let emulator = Emulator::new();
    // One stored resource per kind, so the "another kind holds this name" rows address a
    // name the account really holds — of the wrong kind.
    let held = "shared-name";
    for (kind, _) in KINDS {
        given_resource(&emulator, kind, &format!("{kind}-{held}"), None).await;
    }

    for (kind, _) in KINDS {
        let absent = format!("{kind}-nothing-here");
        let other_kind = KINDS
            .iter()
            .map(|(candidate, _)| *candidate)
            .find(|candidate| *candidate != kind)
            .expect("the table holds more than one kind");
        let wrong_kind = format!("{other_kind}-{held}");

        for name in [&absent, &wrong_kind] {
            let arn = resource_arn(kind, name);
            let listed = list_tags(&emulator, &arn).await;
            assert_eq!(
                listed.status, 404,
                "case {kind} / {name:?}: expected 404 for {arn}, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                listed.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {kind} / {name:?}: expected the modelled not-found code, got {:?}",
                listed.error_type
            );
            assert_eq!(
                listed.error_message(),
                not_found_message(kind, name),
                "case {kind} / {name:?}: unexpected refusal wording, got {:?}",
                listed.body
            );
        }
    }
}

/// The sentence a `ResourceArn` that addresses no DataBrew resource is refused with
/// (`resource_arn_not_a_resource_message` in `src/state/tagged_resources.rs`).
const NOT_A_RESOURCE_MESSAGE: &str =
    "ResourceArn must be the Amazon Resource Name of a DataBrew resource.";

/// A `ResourceArn` that addresses no DataBrew resource at all is a bad INPUT: 400,
/// `ValidationException`, and the sentence naming the member.
///
/// Rows differ along WHAT about the value addresses nothing — the vendor, the resource
/// type, the name, the ARN form itself — and each one clears the modelled `len 20..2048`
/// of `Arn`, so what is asserted is this service's own refusal rather than the boundary
/// validator's.
#[tokio::test]
async fn an_arn_that_addresses_no_databrew_resource_is_refused_as_invalid() {
    let cases = [
        (
            "another vendor's resource",
            "arn:aws:s3:::brew-bucket/orders.csv".to_string(),
        ),
        (
            "an IAM role, which is no DataBrew resource",
            ROLE_ARN.to_string(),
        ),
        (
            "a DataBrew ARN of a resource type DataBrew mints none of",
            format!("{ARN_PREFIX}workspace/orders"),
        ),
        (
            "a DataBrew ARN carrying a type but no name",
            format!("{ARN_PREFIX}dataset/"),
        ),
        (
            "a DataBrew ARN whose resource field names no type",
            format!("{ARN_PREFIX}/orders"),
        ),
        (
            "no ARN at all, long enough to clear the length min of 20",
            "totally-not-an-arn-but-long-enough".to_string(),
        ),
        (
            "the vendor field left empty",
            "arn:aws::us-east-1:000000000000:dataset/orders".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    // A stored dataset, so a refusal cannot be read as "the account holds nothing at all".
    given_resource(&emulator, "dataset", "orders", Some(&json!({"owner": "analytics"}))).await;

    for (case, value) in cases {
        let listed = list_tags(&emulator, &value).await;
        assert_eq!(
            listed.status, 400,
            "case {case:?}: expected 400 for {value}, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the validation code, got {:?}",
            listed.error_type
        );
        assert_eq!(
            listed.error_message(),
            NOT_A_RESOURCE_MESSAGE,
            "case {case:?}: unexpected refusal wording, got {:?}",
            listed.body
        );
    }
}
