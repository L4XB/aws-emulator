// SPDX-License-Identifier: CC0-1.0

//! `DescribeConfigurationAggregators`: the names a request carries are RESOLVED against
//! state before the modelled bound on how many of them it may carry is applied.
//!
//! The rule pinned here: `ConfigurationAggregatorNames` is declared `@length` 0..10
//! (`smithy_query(query="operation",operation="DescribeConfigurationAggregators")`), and
//! that maximum is a documentation bound Config does not apply at the wire. Whatever
//! number of names a request carries, the read resolves them first: a name this account
//! holds no aggregator under is refused with `NoSuchConfigurationAggregatorException`,
//! whose sentence agrees in number with the names the request carried — the singular one
//! for a request naming one aggregator, the plural one for a request naming several — and
//! a request whose names all resolve is SERVED: one reported entry per name, each carrying
//! the ARN the create returned, so a caller that stored that ARN matches what a later read
//! reports.
//!
//! The table spans what the rule generalises over: how many names one request carries —
//! one, several, the published maximum, one past it and well past it — and whether they
//! resolve (all absent, all present, and a mix of the two).
//!
//! Every case drives the emulator the way a client does, through the same
//! `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_connectors::refusal;
use crate::config_setup_and_rule_loop::Emulator;

/// A 12-digit source account id, the form `AccountId`'s `^\d{12}$` pattern allows.
const SOURCE_ACCOUNT: &str = "111122223333";

/// A Region an aggregation source aggregates from.
const SOURCE_REGION: &str = "us-east-1";

/// The published maximum of `ConfigurationAggregatorNameList`
/// (`smithy_query(query="operation",operation="DescribeConfigurationAggregators")`:
/// `ConfigurationAggregatorNames` `@length` 0..10).
const NAME_LIST_MAXIMUM: usize = 10;

/// The sentence a read naming ONE aggregator is refused with when that name resolves to
/// nothing. Written out here rather than read from the service's own constant so this
/// suite PINS it.
const NO_SUCH_AGGREGATOR_TEXT: &str = "The configuration aggregator does not exist. Check \
     the configuration aggregator name and try again.";

/// [`NO_SUCH_AGGREGATOR_TEXT`] for a read naming SEVERAL aggregators, at least one of
/// which resolves to nothing: it echoes none of the names, so it can only state that at
/// least one of them does not resolve, and it says so in the plural.
const NO_SUCH_AGGREGATORS_TEXT: &str = "At least one of the configuration aggregators does \
     not exist. Check the configuration aggregator names and try again.";

/// `count` aggregator names, each distinct and each within the form
/// `ConfigurationAggregatorName` takes (`^[\w\-]+$`, 1..256).
fn names(prefix: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("{prefix}-aggregator-{index:03}"))
        .collect()
}

/// Create the aggregator `name`, over one account aggregation source, and return the ARN
/// the create answered with.
async fn create(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "PutConfigurationAggregator",
            &json!({
                "ConfigurationAggregatorName": name,
                "AccountAggregationSources": [{
                    "AccountIds": [SOURCE_ACCOUNT],
                    "AwsRegions": [SOURCE_REGION],
                }],
            }),
        )
        .await;
    created["ConfigurationAggregator"]["ConfigurationAggregatorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create of {name:?} must return an ARN, got {created}"))
        .to_string()
}

/// The names a describe reported, in the order it reported them.
fn reported(case: &str, answered: &Value) -> Vec<String> {
    answered["ConfigurationAggregators"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected ConfigurationAggregators to be reported, got {answered}")
        })
        .iter()
        .map(|aggregator| {
            aggregator["ConfigurationAggregatorName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row: how many names the request carries, how many of them exist, and whether the
/// read is served.
struct NameCountCase {
    case: &'static str,
    requested: usize,
    created: usize,
}

#[tokio::test]
async fn the_named_aggregators_are_resolved_before_the_name_count_bound() {
    let cases: [NameCountCase; 8] = [
        NameCountCase {
            case: "one name, nothing created",
            requested: 1,
            created: 0,
        },
        NameCountCase {
            case: "one name, created",
            requested: 1,
            created: 1,
        },
        NameCountCase {
            case: "the published maximum, all created",
            requested: NAME_LIST_MAXIMUM,
            created: NAME_LIST_MAXIMUM,
        },
        NameCountCase {
            case: "the published maximum, none created",
            requested: NAME_LIST_MAXIMUM,
            created: 0,
        },
        NameCountCase {
            case: "one past the published maximum, all created",
            requested: NAME_LIST_MAXIMUM + 1,
            created: NAME_LIST_MAXIMUM + 1,
        },
        NameCountCase {
            case: "one past the published maximum, none created",
            requested: NAME_LIST_MAXIMUM + 1,
            created: 0,
        },
        NameCountCase {
            case: "well past the published maximum, all created",
            requested: 25,
            created: 25,
        },
        NameCountCase {
            case: "past the published maximum, all but the last created",
            requested: NAME_LIST_MAXIMUM + 4,
            created: NAME_LIST_MAXIMUM + 3,
        },
    ];

    for NameCountCase {
        case,
        requested,
        created,
    } in cases
    {
        let emulator = Emulator::new();
        let requested_names = names("names", requested);
        for name in requested_names.iter().take(created) {
            create(&emulator, name).await;
        }

        let request = json!({ "ConfigurationAggregatorNames": requested_names });
        if created == requested {
            // Every name resolves, so the read is served however many names it carried.
            let answered = emulator
                .ok("DescribeConfigurationAggregators", &request)
                .await;
            let names_reported = reported(case, &answered);
            assert_eq!(
                names_reported, requested_names,
                "case {case:?}: expected one entry per requested name, got {names_reported:?}"
            );
        } else {
            // At least one name resolves to nothing: the authoritative refusal, not a
            // complaint about the shape of the request.
            let (status, code, message) =
                refusal(&emulator, "DescribeConfigurationAggregators", &request).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "NoSuchConfigurationAggregatorException"),
                "case {case:?}: expected HTTP 400 NoSuchConfigurationAggregatorException, got \
                 {status} {code} with message {message:?}"
            );
            let expected_sentence = if requested > 1 {
                NO_SUCH_AGGREGATORS_TEXT
            } else {
                NO_SUCH_AGGREGATOR_TEXT
            };
            assert_eq!(
                message, expected_sentence,
                "case {case:?}: expected the sentence {expected_sentence:?}, got {message:?}"
            );
            assert!(
                requested_names
                    .iter()
                    .all(|name| !message.contains(name.as_str())),
                "case {case:?}: the sentence must not echo a name the request carried, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_described_aggregator_carries_the_arn_its_create_returned() {
    // The identity a caller stores is the one every later read reports, however many
    // aggregators the account holds and however many names one read asks about.
    let emulator = Emulator::new();
    let held = names("identity", 12);
    let mut created: Vec<(String, String)> = Vec::new();
    for name in &held {
        let arn = create(&emulator, name).await;
        created.push((name.clone(), arn));
    }

    // (case, the names one request asks about)
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("one name", held[..1].to_vec()),
        ("a few names", held[..3].to_vec()),
        (
            "the published maximum",
            held[..NAME_LIST_MAXIMUM].to_vec(),
        ),
        ("past the published maximum", held.clone()),
        ("no name at all, so every aggregator", Vec::new()),
    ];

    for (case, asked) in cases {
        let mut request = json!({});
        if !asked.is_empty() {
            request["ConfigurationAggregatorNames"] = json!(asked);
        }
        let answered = emulator
            .ok("DescribeConfigurationAggregators", &request)
            .await;
        let reported_entries = answered["ConfigurationAggregators"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected entries, got {answered}"))
            .clone();
        let expected: Vec<(String, String)> = if asked.is_empty() {
            created.clone()
        } else {
            created
                .iter()
                .filter(|(name, _)| asked.contains(name))
                .cloned()
                .collect()
        };
        assert_eq!(
            reported_entries.len(),
            expected.len(),
            "case {case:?}: expected {} entrie(s), got {answered}",
            expected.len(),
        );
        for (name, arn) in &expected {
            let entry = reported_entries
                .iter()
                .find(|entry| entry["ConfigurationAggregatorName"].as_str() == Some(name.as_str()))
                .unwrap_or_else(|| panic!("case {case:?}: expected {name:?} in {answered}"));
            let reported_arn = entry["ConfigurationAggregatorArn"].as_str().unwrap_or_default();
            assert_eq!(
                reported_arn, arn,
                "case {case:?}: expected {name:?} to carry the ARN its create returned \
                 ({arn:?}), got {reported_arn:?}"
            );
            let sources = entry["AccountAggregationSources"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected the sources in {entry}"));
            assert_eq!(
                sources.len(),
                1,
                "case {case:?}: expected the one source the create carried, got {entry}"
            );
            assert_eq!(
                sources[0]["AccountIds"],
                json!([SOURCE_ACCOUNT]),
                "case {case:?}: expected the source accounts the create carried, got {entry}"
            );
            assert_eq!(
                sources[0]["AwsRegions"],
                json!([SOURCE_REGION]),
                "case {case:?}: expected the source Regions the create carried, got {entry}"
            );
            for member in ["CreationTime", "LastUpdatedTime"] {
                assert!(
                    entry[member].is_number() || entry[member].is_string(),
                    "case {case:?}: expected {member} to be reported, got {entry}"
                );
            }
        }
    }
}
