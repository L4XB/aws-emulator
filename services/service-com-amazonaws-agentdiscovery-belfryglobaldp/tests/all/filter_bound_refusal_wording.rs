// SPDX-License-Identifier: CC0-1.0

//! How `SearchPublicRecords` words a refusal of a filter operand past one of the
//! documented `filters` bounds.
//!
//! The bounds themselves are documented on the member
//! (`smithy_query(query="doc", shape="SearchPublicRecordsRequest", member="filters")`:
//! "at most 10 conditions, `$in` takes 1-25 values"), and a filter past them is answered
//! with a `ValidationException`. The sentence that refusal carries is part of the
//! contract for the error class: it names the operator the request used, the field whose
//! condition carries the operand where the bound sits on a field's operand, and the
//! documented bounds — and nothing else, so it carries neither the member the expression
//! arrived in nor the count the request happened to send.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::state::ERROR_CODE_INVALID_ARGUMENT;
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// How many conditions one expression may carry, and so how many branches a `$and` / `$or`
/// may hold: the `filters` member documents "at most 10 conditions", and `{}` — an
/// expression naming no condition at all — "is invalid".
const CONDITION_BOUNDS: (usize, usize) = (1, 10);

/// How many values one `$in` may carry: the `filters` member documents "`$in` takes 1-25
/// values".
const IN_VALUE_BOUNDS: (usize, usize) = (1, 25);

/// A router serving this service over the index it stands up for itself: whether a filter
/// operand is within its bound never depends on what the index holds.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// The sentence refusing a `$and` / `$or` whose branches are not an array within the
/// documented condition bound.
fn branch_refusal(operator: &str) -> String {
    let (min, max) = CONDITION_BOUNDS;
    format!("{operator} takes an array of {min}-{max} objects.")
}

/// The sentence refusing an `$in` on `field` whose operand is not an array within the
/// documented value bound.
fn in_refusal(field: &str) -> String {
    let (min, max) = IN_VALUE_BOUNDS;
    format!("$in on '{field}' takes an array of {min}-{max} values.")
}

/// `n` single-condition objects, the form `$and` and `$or` take branches in.
fn conditions(n: usize) -> Vec<Value> {
    (0..n)
        .map(|index| json!({ "domain": { "$eq": format!("absent-{index}.invalid") } }))
        .collect()
}

/// `n` filter values, the form `$in` takes its operand in.
fn values(n: usize) -> Vec<Value> {
    (0..n).map(|index| json!(format!("v{index}"))).collect()
}

/// One case: the filter expression, and the whole message the refusal must carry.
struct Refused {
    case: &'static str,
    filters: Value,
    message: String,
}

/// A filter operand outside a documented bound is refused with that rule's own sentence,
/// whichever operator carries it, whichever field the condition names, and whether the
/// operand is an array past the bound, an empty array or not an array at all.
#[tokio::test]
async fn a_filter_operand_past_a_documented_bound_is_refused_in_the_rules_own_words() {
    let (min_branches, max_branches) = CONDITION_BOUNDS;
    let (min_values, max_values) = IN_VALUE_BOUNDS;
    let cases: Vec<Refused> = vec![
        Refused {
            case: "$or one branch past the documented maximum",
            filters: json!({ "$or": conditions(max_branches + 1) }),
            message: branch_refusal("$or"),
        },
        Refused {
            case: "$and one branch past the documented maximum",
            filters: json!({ "$and": conditions(max_branches + 1) }),
            message: branch_refusal("$and"),
        },
        Refused {
            case: "$or far past the documented maximum",
            filters: json!({ "$or": conditions(max_branches * 3) }),
            message: branch_refusal("$or"),
        },
        Refused {
            case: "$or one branch short of the documented minimum",
            filters: json!({ "$or": conditions(min_branches - 1) }),
            message: branch_refusal("$or"),
        },
        Refused {
            case: "$and over no branch",
            filters: json!({ "$and": [] }),
            message: branch_refusal("$and"),
        },
        Refused {
            case: "$or whose operand is an object, not an array",
            filters: json!({ "$or": { "domain": { "$eq": "acme.example" } } }),
            message: branch_refusal("$or"),
        },
        Refused {
            case: "$and whose operand is a string",
            filters: json!({ "$and": "recordType" }),
            message: branch_refusal("$and"),
        },
        // `$in`'s bound sits on a field's operand, so the refusal names that field. The
        // fields are the ones the `filters` member documents; the rows below span them
        // rather than only the ones a recorded refusal happened to name.
        Refused {
            case: "$in on identifier one value past the documented maximum",
            filters: json!({ "identifier": { "$in": values(max_values + 1) } }),
            message: in_refusal("identifier"),
        },
        Refused {
            case: "$in on provenance one value past the documented maximum",
            filters: json!({ "provenance": { "$in": values(max_values + 1) } }),
            message: in_refusal("provenance"),
        },
        Refused {
            case: "$in on recordVersion far past the documented maximum",
            filters: json!({ "recordVersion": { "$in": values(max_values * 2) } }),
            message: in_refusal("recordVersion"),
        },
        Refused {
            case: "$in on descriptorType one value short of the documented minimum",
            filters: json!({ "descriptorType": { "$in": values(min_values - 1) } }),
            message: in_refusal("descriptorType"),
        },
        Refused {
            case: "$in on recordType whose operand is a string, not an array",
            filters: json!({ "recordType": { "$in": "AGENT" } }),
            message: in_refusal("recordType"),
        },
        Refused {
            case: "$in on domain inside a branch, one value past the documented maximum",
            filters: json!({ "$or": [{ "domain": { "$in": values(max_values + 1) } }] }),
            message: in_refusal("domain"),
        },
    ];

    let router = router();
    for Refused {
        case,
        filters,
        message,
    } in cases
    {
        let (status, response) = search(&router, &json!({ "filters": filters })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert!(
            response["__type"]
                .as_str()
                .is_some_and(|code| code.contains("ValidationException")),
            "case {case:?}: expected a ValidationException, got {response}"
        );
        assert_eq!(
            response["errorCode"].as_str(),
            Some(ERROR_CODE_INVALID_ARGUMENT),
            "case {case:?}: expected the errorCode {ERROR_CODE_INVALID_ARGUMENT}, got {response}"
        );
        assert_eq!(
            response["message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected the message {message:?}, got {response}"
        );
    }
}

/// An operand AT a documented bound is admitted: the bounds are inclusive, so the refusal
/// wording above is only ever the answer to an operand genuinely outside them.
#[tokio::test]
async fn an_operand_at_a_documented_bound_is_admitted() {
    let (min_branches, max_branches) = CONDITION_BOUNDS;
    let (min_values, max_values) = IN_VALUE_BOUNDS;
    let cases: Vec<(String, Value)> = vec![
        (
            format!("$or over {max_branches} branches"),
            json!({ "$or": conditions(max_branches) }),
        ),
        (
            format!("$or over {min_branches} branch"),
            json!({ "$or": conditions(min_branches) }),
        ),
        (
            format!("$and over {max_branches} branches"),
            json!({ "$and": conditions(max_branches) }),
        ),
        (
            format!("$in on domain over {max_values} values"),
            json!({ "domain": { "$in": values(max_values) } }),
        ),
        (
            format!("$in on identifier over {min_values} value"),
            json!({ "identifier": { "$in": values(min_values) } }),
        ),
    ];

    let router = router();
    for (case, filters) in cases {
        let (status, response) = search(&router, &json!({ "filters": filters })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        assert!(
            response["records"].is_array(),
            "case {case:?}: a search answers the required records member, got {response}"
        );
    }
}
