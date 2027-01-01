// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the missing-resource sentence a DISTRIBUTION configuration's lookup
//! carries, over configurations whose FAN-OUT differs — how many target Regions the configuration
//! distributed to while it existed, the MULTI-Region ones included.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: WHICH missing-resource sentence a refusal carries is a property of the
//! ROUTE the lookup was made on, never of the configuration's contents — so a distribution
//! configuration an ARN resolves nothing for is quoted by that ARN alone on that family's own
//! read, whose whole subject is the ARN, and reported as the required resource it is, naming
//! the kind the ARN identifies, by
//! the routes that MUTATE one (its update, its delete, a tagging write) — whatever the
//! configuration's `distributions` held, whether an update rewrote
//! that list, and whatever form the ARN takes. The refusal
//! itself is the error the model defines for a
//! resource this service does not hold (`ResourceNotFoundException`, HTTP 404; the shape carries
//! one `message` member and no text of its own,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`), and the ARN, as the request
//! carried it, is each sentence's only variable part.
//!
//! The rows span what the rule generalises over: the NUMBER of target Regions the configuration
//! distributed to — one, two, three and four, the list carrying no bound of its own
//! (`smithy_query(query="shape",shape="DistributionList")`) and "A Region can appear at most once
//! in the list" (`smithy_query(query="operation",operation="CreateDistributionConfiguration")`)
//! bounding how the targets differ — whether an update widened or narrowed that list before the
//! delete, and the AMI settings an entry carries.
//!
//! Which ROUTE the lookup came in on is the sibling suite's axis
//! (`configuration_miss_sentence_by_call_site`, which asks a configuration's read, its update, a
//! tagging write and a pipeline's reference to it, for both configuration families, and pins the
//! boundary that keeps this from being one sentence per service: the INFRASTRUCTURE
//! configuration's own read quotes the ARN by itself and names no kind). This
//! suite adds the one
//! route that suite does not reach, the DISTRIBUTION configuration's own delete, asked of the
//! multi-Region configuration's dead ARN.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness is the sibling suite's: one request builder signed for `imagebuilder`, one
// dispatcher and one set of answer accessors serve every suite of this crate.
use super::image_pipeline_schedule::{assert_ok, call, emulator, text};
// The two sentences themselves, and the assertion that one call carried one of them, are the
// sibling call-site suite's: this suite asks the SAME rule of a different axis, so it reads them
// from there rather than keeping a second copy that can drift.
use crate::configuration_miss_sentence_by_call_site::{
    arn_sentence, assert_reports_missing, kind_sentence,
};

/// The Region every call of the shared harness is signed for, and one of the targets a row may
/// distribute to.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// Target Regions a row distributes to, beside [`REGION`]. Each is a Region of the commercial
/// partition, which is what a distribution target has to name.
const OTHER_TARGETS: [&str; 3] = ["eu-west-1", "ap-southeast-2", "us-east-1"];

/// The kind token this model names a distribution configuration by.
const DISTRIBUTION_KIND: &str = "DistributionConfiguration";

/// `GET /GetDistributionConfiguration` for `arn`.
fn distribution_read(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// `DELETE /DeleteDistributionConfiguration` for `arn`.
fn distribution_delete(arn: &str) -> String {
    format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// One `distributions` entry naming `region` as its target. `named` carries the output AMI name
/// the entry asks for, which has to include the build-date tag; `None` leaves the AMI settings
/// for Image Builder to resolve, which still names the output they are the settings for.
fn entry(region: &str, named: Option<&str>) -> Value {
    let settings = match named {
        Some(name) => json!({ "name": format!("{name}-{{{{ imagebuilder:buildDate }}}}") }),
        None => json!({}),
    };
    json!({ "region": region, "amiDistributionConfiguration": settings })
}

/// The `distributions` list of a configuration distributing to the first `targets` Regions of
/// [`REGION`] followed by [`OTHER_TARGETS`], so no target is named twice.
fn fan_out(targets: usize, named: Option<&str>) -> Value {
    let regions = std::iter::once(REGION).chain(OTHER_TARGETS);
    Value::Array(
        regions
            .take(targets)
            .map(|region| entry(region, named))
            .collect(),
    )
}

/// The Regions `distributions` names, in the order the stored list holds them.
fn targets_of(case: &str, distributions: &Value) -> Vec<String> {
    distributions
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a distributions list in {distributions}"))
        .iter()
        .map(|entry| text(case, entry, "region"))
        .collect()
}

/// One configuration this suite stores and then deletes: what it distributed to while it existed.
struct FanOut {
    /// What this row is, named in every assertion about it.
    case: &'static str,
    /// The configuration's name, which is also the name field of the ARN it is minted under.
    name: &'static str,
    /// How many target Regions the create asks for.
    created: usize,
    /// How many target Regions an update rewrites the list to, where a row has one.
    updated: Option<usize>,
    /// The output AMI name the entries ask for, where a row names one.
    named: Option<&'static str>,
    /// Whether this is the MULTI-Region row the recorded cluster was observed on, which the
    /// delete-route test asks for by name rather than by the shape of a row.
    multi_region: bool,
}

/// The rows: the fan-out a distribution configuration may carry, one target through three, and
/// the two directions an update can move it in.
const ROWS: [FanOut; 5] = [
    FanOut {
        case: "a configuration that distributed to one Region",
        name: "fan-out-one",
        created: 1,
        updated: None,
        named: None,
        multi_region: false,
    },
    FanOut {
        case: "a configuration that distributed to two Regions",
        name: "fan-out-two",
        created: 2,
        updated: None,
        named: None,
        multi_region: true,
    },
    FanOut {
        case: "a configuration that distributed to three Regions, naming its output AMIs",
        name: "fan-out-three",
        created: 3,
        updated: None,
        named: Some("fan-out-three"),
        multi_region: false,
    },
    FanOut {
        case: "a configuration an update widened to four Regions",
        name: "fan_out_widened_2",
        created: 1,
        updated: Some(4),
        named: None,
        multi_region: false,
    },
    FanOut {
        case: "a configuration an update narrowed to one Region",
        name: "fan-out-narrowed",
        created: 3,
        updated: Some(1),
        named: None,
        multi_region: false,
    },
];

/// Store the configuration `row` describes, assert the fan-out it asked for is what the store
/// holds, then delete it — answering the ARN that no longer resolves.
async fn store_then_delete(router: &MultiServiceRouter, row: &FanOut) -> String {
    let case = row.case;
    let (status, created) = call(
        router,
        "PUT",
        "/CreateDistributionConfiguration",
        Some(&json!({
            "name": row.name,
            "clientToken": format!("create-{}", row.name),
            "distributions": fan_out(row.created, row.named),
        })),
    )
    .await;
    let created = assert_ok(case, status, created);
    let arn = text(case, &created, "distributionConfigurationArn");

    let mut targets = row.created;
    if let Some(widened) = row.updated {
        let (status, updated) = call(
            router,
            "PUT",
            "/UpdateDistributionConfiguration",
            Some(&json!({
                "distributionConfigurationArn": arn,
                "clientToken": format!("update-{}", row.name),
                "distributions": fan_out(widened, row.named),
            })),
        )
        .await;
        assert_ok(case, status, updated);
        targets = widened;
    }

    // The row is about a configuration with THIS fan-out, so the store has to hold it before the
    // delete: read it back and compare the targets it distributes to with the ones asked for.
    let (status, read) = call(router, "GET", &distribution_read(&arn), None).await;
    let read = assert_ok(case, status, read);
    let configuration = read
        .get("distributionConfiguration")
        .unwrap_or_else(|| panic!("case {case:?}: expected a distributionConfiguration in {read}"));
    let stored = configuration
        .get("distributions")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let expected: Vec<String> = targets_of(case, &fan_out(targets, row.named));
    let actual = targets_of(case, &stored);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the targets {expected:?}, got {actual:?}"
    );

    let (status, cleared) = call(router, "DELETE", &distribution_delete(&arn), None).await;
    assert_ok(case, status, cleared);
    arn
}

/// RULE: the distribution configuration's own read reports an ARN the calling Region holds
/// nothing under by quoting that ARN alone, whatever
/// the fan-out of the configuration the ARN named — and the ARN is that sentence's only variable
/// part.
#[tokio::test]
async fn a_deleted_configuration_is_quoted_by_its_arn_whatever_its_fan_out() {
    let router = emulator();

    // What each row's sentence is left with once its own ARN is stripped out of it, so the rows
    // can be compared against EACH OTHER rather than each against the same constant.
    let mut skeletons: Vec<(&str, String)> = Vec::new();

    for row in &ROWS {
        let arn = store_then_delete(&router, row).await;
        let expected = arn_sentence(&arn);
        let message = assert_reports_missing(
            &router,
            row.case,
            "GET",
            &distribution_read(&arn),
            None,
            &expected,
        )
        .await;
        skeletons.push((row.case, message.replace(arn.as_str(), "<arn>")));

        // A read writes nothing, so the same dead ARN read again answers the same sentence.
        assert_reports_missing(
            &router,
            &format!("{}, read again", row.case),
            "GET",
            &distribution_read(&arn),
            None,
            &expected,
        )
        .await;
    }

    // An ARN of the same family nothing ever created is reported the same way, so the sentence
    // follows the route the lookup was made on rather than the history of the ARN.
    let absent = format!(
        "arn:aws:imagebuilder:{REGION}:{ACCOUNT}:distribution-configuration/fan_out_absent_7"
    );
    assert_reports_missing(
        &router,
        "a configuration nothing created",
        "GET",
        &distribution_read(&absent),
        None,
        &arn_sentence(&absent),
    )
    .await;

    // Every row's sentence, its own ARN taken out, is the SAME text: the rows differ in the ARN
    // alone, so the sentence's fixed part is what they share.
    let (first_case, first) = skeletons.first().expect("the rows are not empty").clone();
    for (case, skeleton) in &skeletons[1..] {
        assert_eq!(
            skeleton, &first,
            "case {case:?}: expected the fixed text {first:?} that {first_case:?} carried, got \
             {skeleton:?}"
        );
    }
}

/// RULE, on the one route the sibling call-site suite does not reach: the DISTRIBUTION
/// configuration's own DELETE, asked again for the multi-Region configuration's dead ARN, names
/// the kind that ARN identifies as every route that resolves one for something else does — while
/// the family's own read of the same ARN quotes that ARN alone. (That suite covers the read, the
/// update, a tagging
/// write and a pipeline's reference, and pins the ARN-only boundary of both families' reads.)
#[tokio::test]
async fn the_delete_of_the_dead_multi_region_configuration_names_its_kind() {
    let router = emulator();

    // The MULTI-Region row: the fan-out the recorded cluster this suite answers was observed on.
    let multi_region = ROWS
        .iter()
        .find(|row| row.multi_region)
        .expect("one row is marked multi-Region");
    let arn = store_then_delete(&router, multi_region).await;

    assert_reports_missing(
        &router,
        "the delete of the deleted multi-Region configuration",
        "DELETE",
        &distribution_delete(&arn),
        None,
        &kind_sentence(DISTRIBUTION_KIND, &arn),
    )
    .await;
}
