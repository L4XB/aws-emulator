// SPDX-License-Identifier: CC0-1.0

//! A listing filter value the dimension it selects on can read NO comparand out
//! of.
//!
//! The rule under test: where a filter member documents that a dimension's
//! values are spelled in a FORM other than the string itself — "Specify a number
//! of days, such as `14`" for `LookBackPeriodInDays`, "Specify `true` or `false`"
//! for `RestartNeeded`
//! (`smithy_query(query="doc",shape="RecommendedActionFilter",member="values")`)
//! — a value that form reads nothing out of is an alternative nothing can match,
//! so the request is refused `InvalidParameterValueException` (HTTP 400), naming
//! the dimension, the value exactly as sent and what to send instead. It is never
//! answered HTTP 200 with an empty page, nor with an aggregate row totalling
//! zero: a client cannot tell either apart from the authoritative statement that
//! the account holds nothing like that.
//!
//! A value the form DOES read a comparand out of is served, whatever its
//! spelling (`TRUE`, ` 014 `) and whether or not anything in the store carries
//! that comparand — for a dimension compared as the string it is, the spelling IS
//! the comparand, so nothing it carries can be unreadable. The contrast rows
//! below pin that side.
//!
//! The rows differ along what the rule generalises over: the dimension and its
//! form, the way a value falls outside that form (a word, a truncation, a digit
//! group for a boolean, a decimal or a number past the member's range for a
//! whole number of days, a wildcard the member documents as literal), where the
//! value sits (alone, beside a readable one, in the second of two filters), and
//! the operation it is driven through — both operations that filter the
//! recommended-action store, which must answer one filter list alike. Every case
//! drives the service the way a client does: an awsJson1_0 `POST /` through the
//! same [`MultiServiceRouter`] the emulator binary mounts.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_rule_lifecycle::{call, emulator_with_engine, error_code, member};
use crate::error_payloads::error_message;
use crate::recommended_actions::{action_id, record, stored, MEMBER_ACCOUNT_ID};

/// The two operations that report over the recommended-action store through the
/// same selection, as `(operation, the member its response lists)`.
const ACTION_OPERATIONS: [(&str, &str); 2] = [
    ("ListRecommendedActions", "recommendedActions"),
    (
        "ListRecommendedActionSummaries",
        "recommendedActionSummaries",
    ),
];

/// A store holding actions on both sides of each typed dimension, so a refusal
/// below is about the value and not about an empty inventory: lookback periods
/// of 14 and 93 days, restart needed and not.
fn emulator_with_inventory() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    record(
        &engine,
        vec![
            stored(
                1,
                "vol-aaa1",
                engine::EMULATOR_ACCOUNT_ID,
                "us-east-1",
                14,
                "UpgradeEbsVolumeType",
                Some("gp2"),
                false,
                &[("env", "prod")],
            ),
            stored(
                2,
                "vol-bbb2",
                MEMBER_ACCOUNT_ID,
                "us-west-2",
                93,
                "SnapshotAndDeleteUnattachedEbsVolume",
                Some("io1"),
                true,
                &[("env", "test")],
            ),
        ],
    );
    router
}

/// A request carrying `filters` and nothing else — the member both operations
/// share, so one body drives either.
fn with_filters(filters: Value) -> Value {
    json!({ "filters": filters })
}

/// One filter on `name` accepting `values`.
fn filter(name: &str, values: &[&str]) -> Value {
    json!([{ "name": name, "values": values }])
}

/// The message the rule prescribes for a value a BOOLEAN dimension reads nothing
/// out of: the dimension, the value exactly as sent, and the two spellings its
/// member documents ("Specify `true` or `false`"), in this service's one wording
/// for a value outside a value set.
fn expected_boolean_message(value: &str) -> String {
    format!("Invalid RestartNeeded value: {value}. Valid values: true, false")
}

/// The message the rule prescribes for a value a NUMBER-OF-DAYS dimension reads
/// nothing out of: the dimension, the value exactly as sent, and the form its
/// member documents ("Specify a number of days"), which is no enumerable set.
fn expected_days_message(value: &str) -> String {
    format!("Invalid LookBackPeriodInDays value: {value}. Specify a number of days.")
}

/// One refusal row: what a failing assertion calls it, the `filters` the request
/// carries, and the message the refusal must carry.
struct Refused {
    case: &'static str,
    filters: Value,
    message: String,
}

/// Every way a value of a typed dimension can name no comparand, all of which
/// `FilterValue`'s own constraints admit (`@length(1..255)` and
/// `^[a-zA-Z0-9\-_\.\*\?\s]+$`,
/// `smithy_query(query="shape",shape="FilterValues")`), so the protocol boundary
/// hands each to the handler.
fn refused_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "a word for a boolean",
            filters: filter("RestartNeeded", &["yes"]),
            message: expected_boolean_message("yes"),
        },
        Refused {
            case: "the other word for a boolean",
            filters: filter("RestartNeeded", &["no"]),
            message: expected_boolean_message("no"),
        },
        Refused {
            case: "a truncation of a documented boolean spelling",
            filters: filter("RestartNeeded", &["tru"]),
            message: expected_boolean_message("tru"),
        },
        Refused {
            case: "a digit group for a boolean",
            filters: filter("RestartNeeded", &["1"]),
            message: expected_boolean_message("1"),
        },
        Refused {
            // "Wildcards aren't supported. An asterisk (`*`) or a question mark
            // (`?`) in a value matches only that literal character", so a
            // wildcard names no boolean.
            case: "a wildcard for a boolean",
            filters: filter("RestartNeeded", &["*"]),
            message: expected_boolean_message("*"),
        },
        Refused {
            case: "an unreadable boolean sent BESIDE a readable one",
            filters: filter("RestartNeeded", &["true", "yes"]),
            message: expected_boolean_message("yes"),
        },
        Refused {
            case: "a word for a number of days",
            filters: filter("LookBackPeriodInDays", &["fourteen"]),
            message: expected_days_message("fourteen"),
        },
        Refused {
            case: "a number of days carrying its unit",
            filters: filter("LookBackPeriodInDays", &["14d"]),
            message: expected_days_message("14d"),
        },
        Refused {
            case: "a fractional number of days",
            filters: filter("LookBackPeriodInDays", &["1.5"]),
            message: expected_days_message("1.5"),
        },
        Refused {
            // Past the modelled member's 32-bit range, so it names no number of
            // days the service could compare against one.
            case: "a number of days past the member's range",
            filters: filter("LookBackPeriodInDays", &["99999999999"]),
            message: expected_days_message("99999999999"),
        },
        Refused {
            case: "a wildcard for a number of days",
            filters: filter("LookBackPeriodInDays", &["?"]),
            message: expected_days_message("?"),
        },
        Refused {
            case: "an unreadable number of days sent BESIDE a readable one",
            filters: filter("LookBackPeriodInDays", &["14", "fourteen"]),
            message: expected_days_message("fourteen"),
        },
        Refused {
            case: "an unreadable value in the SECOND of two filters",
            filters: json!([
                { "name": "ResourceType", "values": ["EbsVolume"] },
                { "name": "RestartNeeded", "values": ["yes"] },
            ]),
            message: expected_boolean_message("yes"),
        },
        Refused {
            case: "an unreadable value in the FIRST of two filters",
            filters: json!([
                { "name": "LookBackPeriodInDays", "values": ["fourteen"] },
                { "name": "ResourceType", "values": ["EbsVolume"] },
            ]),
            message: expected_days_message("fourteen"),
        },
    ]
}

/// A value of a typed dimension that names no comparand is REFUSED — by both
/// operations that report over the recommended-action store, with the same
/// status, code and message — rather than answered with a page or a total that
/// reads as a result.
#[tokio::test]
async fn a_filter_value_naming_no_comparand_is_refused() {
    let router = emulator_with_inventory();

    for row in refused_rows() {
        let mut answers: Vec<(u16, String, String)> = Vec::new();
        for (operation, _) in ACTION_OPERATIONS {
            let case = format!("{} via {operation}", row.case);
            let (status, body) = call(&router, operation, &with_filters(row.filters.clone())).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a filter value naming no comparand must be refused, got {status} \
                 and {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                row.message,
                "case {case:?}: expected message {:?}, got {:?}",
                row.message,
                error_message(&body)
            );
            answers.push((status, error_code(&body), error_message(&body)));
        }
        let case = row.case;
        assert_eq!(
            answers[0], answers[1],
            "case {case:?}: both operations must judge one filter list alike, got {:?} from {} and \
             {:?} from {}",
            answers[0], ACTION_OPERATIONS[0].0, answers[1], ACTION_OPERATIONS[1].0
        );
    }
}

/// The refusal replaces nothing a caller could have meant: neither operation
/// reports a result for such a request, so the summary carries no aggregate row
/// and the listing no page.
#[tokio::test]
async fn a_refused_filter_value_yields_no_page_and_no_total() {
    let router = emulator_with_inventory();

    for row in refused_rows() {
        for (operation, listed) in ACTION_OPERATIONS {
            let case = format!("{} via {operation}", row.case);
            let (_, body) = call(&router, operation, &with_filters(row.filters.clone())).await;
            assert!(
                body.get(listed).is_none(),
                "case {case:?}: a refusal must report no {listed}, got {body}"
            );
            assert!(
                body.get("nextToken").is_none(),
                "case {case:?}: a refusal must carry no nextToken, got {body}"
            );
        }
    }
}

/// Every spelling a typed dimension's form DOES read a comparand out of is
/// served, selecting on that comparand — including a comparand nothing in the
/// store carries, which selects nothing and is reported as an empty page and a
/// zero total, and a dimension compared as the string it is, where every value
/// is a comparand.
#[tokio::test]
async fn a_filter_value_naming_a_comparand_is_served() {
    let router = emulator_with_inventory();

    // (case, the filter list, the action ids the listing must report)
    let served: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "a boolean spelled as the model spells it",
            filter("RestartNeeded", &["true"]),
            vec![action_id(2)],
        ),
        (
            "a boolean in upper case",
            filter("RestartNeeded", &["TRUE"]),
            vec![action_id(2)],
        ),
        (
            "a boolean padded with whitespace",
            filter("RestartNeeded", &[" false "]),
            vec![action_id(1)],
        ),
        (
            "a number of days as the model spells it",
            filter("LookBackPeriodInDays", &["14"]),
            vec![action_id(1)],
        ),
        (
            "a number of days with a leading zero and padding",
            filter("LookBackPeriodInDays", &[" 093 "]),
            vec![action_id(2)],
        ),
        (
            // A number, so it names a comparand; no action carries it, so the
            // selection is empty — the one outcome that IS "the account holds
            // nothing like that".
            "a number of days no action carries",
            filter("LookBackPeriodInDays", &["21"]),
            vec![],
        ),
        (
            // Negative is a number too, and the member admits the sign
            // character (`^[a-zA-Z0-9\-_\.\*\?\s]+$`).
            "a negative number of days",
            filter("LookBackPeriodInDays", &["-1"]),
            vec![],
        ),
        (
            // Compared as the string it is, so a value nothing carries selects
            // nothing rather than being refused.
            "a string-compared dimension's value no action carries",
            filter("ResourceId", &["vol-nothing"]),
            vec![],
        ),
    ];

    for (case, filters, expected) in served {
        let (operation, listed) = ACTION_OPERATIONS[0];
        let (status, body) = call(&router, operation, &with_filters(filters.clone())).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a value naming a comparand must be served, got {status} and {body}"
        );
        let reported: Vec<String> = member(&body, listed)
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: {listed} must be a list, got {body}"))
            .iter()
            .map(|action| {
                action
                    .get("recommendedActionId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );

        // The summary of the same selection totals exactly what the listing
        // reported, so the served side agrees across both operations.
        let (operation, listed) = ACTION_OPERATIONS[1];
        let (status, body) = call(&router, operation, &with_filters(filters)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the summary must serve it too, got {status} and {body}"
        );
        let rows = member(&body, listed)
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: {listed} must be a list, got {body}"));
        assert_eq!(
            rows.len(),
            1,
            "case {case:?}: the summary reports its one aggregate row, got {body}"
        );
        let counted = rows[0]
            .get("total")
            .and_then(|total| total.get("recommendedActionCount"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: the row must carry a count, got {body}"));
        assert_eq!(
            counted,
            i64::try_from(expected.len()).expect("a small fixture"),
            "case {case:?}: the row must total the actions the listing reported, got {body}"
        );
    }
}
