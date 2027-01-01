// SPDX-License-Identifier: CC0-1.0

//! WHERE the `Filter$Operator` domain is stated, driven over the real wire path through
//! both operations that share this crate's one filter pre-check
//! (`crate::state::validate_filters`, read by `ListLinuxSubscriptions` and
//! `ListLinuxSubscriptionInstances`).
//!
//! The rule: a member targeting a modelled enum is admitted or refused by that enum alone,
//! so the WIRE domain is stated ONCE — by the generated input schema the framework's boundary
//! walk checks before any handler runs — and a request carrying a value outside it is
//! answered with the constraint envelope that walk's refusal is worded into
//! (`src/service/validation.rs`), never with a sentence a handler or the state layer wrote.
//! The shared pre-check therefore states only what the model cannot: the `Filter$Name`
//! values a given list addresses, which of the modelled operators the member a name
//! addresses admits, and a filter that carries no `Values` at all.
//!
//! The rows span what the rule generalises over: which list is called (and so which
//! `Filter$Name` the request carries), the form of the rejected value (a word outside the
//! set, the spelling the documentation words, a member of the set recased, a member of the
//! set with punctuation or surrounding space), and the position of the offending filter in
//! the `Filters` list. Every value the domain DOES admit — each member of the set, and an
//! absent `Operator` — is accepted by the same requests, so the rows above are refused for
//! the enum and not for something every filtered request fails.

use serde_json::json;

use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::ops::types::OPERATOR_VALUES;
use service_common::validation_message::hashed_enum_order;

use crate::harness::{call, harness};

/// The two `Filters`-driven lists (`OPERATIONS.md`): where each is reached, and a
/// `Filter$Name` it addresses onto a text-valued member, which every modelled operator
/// applies to.
const LISTS: &[(&str, &str, &str)] = &[
    (
        "ListLinuxSubscriptions",
        "/subscription/ListLinuxSubscriptions",
        "SubscriptionName",
    ),
    (
        "ListLinuxSubscriptionInstances",
        "/subscription/ListLinuxSubscriptionInstances",
        "Region",
    ),
];

/// Values the `Operator` enum does not admit, each inside its modelled `@length 1..20` so
/// the enum is the one constraint the request fails.
const OUTSIDE_THE_SET: &[(&str, &str)] = &[
    ("a word outside the set", "NotAnOperator"),
    ("the documented lowercase spelling", "equals"),
    ("a member of the set, recased", "notequal"),
    ("a member of the set with punctuation", "Equal!"),
    ("a member of the set with a leading space", " Contains"),
];

/// A `Filters` list of `length` elements whose element at `position` (1-based) carries
/// `operator`, the others the modelled `Equal`.
fn filters(name: &str, position: usize, operator: &str, length: usize) -> serde_json::Value {
    let elements: Vec<serde_json::Value> = (1..=length)
        .map(|index| {
            json!({
                "Name": name,
                "Values": ["anything"],
                "Operator": if index == position { operator } else { "Equal" },
            })
        })
        .collect();
    json!({ "Filters": elements })
}

#[tokio::test]
async fn the_operator_domain_is_stated_by_the_model_and_the_pre_check_states_what_it_cannot() {
    let h = harness();

    // The listing a refusal of this enum carries, read from the shared derivation the one
    // refusal formatter uses, over the crate's generated table of the enum's values — the
    // single statement of the domain left in this crate.
    let listed = hashed_enum_order(OPERATOR_VALUES).join(", ");

    for (label, path, name) in LISTS {
        // A value outside the domain is refused by the boundary walk, at the offending
        // filter's own position, with the constraint envelope — whatever its form and
        // wherever in the list it sits.
        for (form, operator) in OUTSIDE_THE_SET {
            for (position, length) in [(1, 1), (2, 2), (3, 4)] {
                let case =
                    format!("{label} with {form} at filter {position} of {length}");
                let reply = call(&h, path, &filters(name, position, operator, length)).await;
                reply.error(&case, 400, "ValidationException");
                let expected = format!(
                    "1 validation error detected: Value '{operator}' at \
                     'filters.{position}.member.operator' failed to satisfy constraint: Member \
                     must satisfy enum value set: [{listed}]"
                );
                assert_eq!(
                    reply.message(),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    reply.message()
                );
                assert!(
                    !reply.message().starts_with("Filters."),
                    "case {case:?}: the refusal must be the boundary's envelope and not a \
                     handler-worded sentence, got {:?}",
                    reply.message()
                );
            }
        }

        // Every value the domain admits, and the absent `Operator` the model also allows,
        // is accepted by the same request.
        for operator in OPERATOR_VALUES {
            let case = format!("{label} with the modelled operator {operator:?}");
            call(&h, path, &filters(name, 1, operator, 2))
                .await
                .ok(&case);
        }
        let case = format!("{label} with no operator at all");
        call(
            &h,
            path,
            &json!({ "Filters": [{ "Name": name, "Values": ["anything"] }] }),
        )
        .await
        .ok(&case);

        // What the shared pre-check DOES state, reached through the same operation: a
        // `Filter$Name` this list does not address, and a filter carrying no `Values`
        // member — neither of which the model can express, so both are the pre-check's own
        // sentence rather than the boundary's envelope.
        let case = format!("{label} with a name it does not address");
        let reply = call(
            &h,
            path,
            &json!({ "Filters": [{ "Name": "NotAFilterName", "Values": ["anything"] }] }),
        )
        .await;
        reply.error(&case, 400, "ValidationException");
        let expected = "Invalid Filter name NotAFilterName";
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the pre-check's own refusal of an unaddressed name \
             {expected:?}, got {:?}",
            reply.message()
        );

        let case = format!("{label} with a filter carrying no values");
        let reply = call(
            &h,
            path,
            &json!({ "Filters": [{ "Name": name, "Operator": "Equal" }] }),
        )
        .await;
        reply.error(&case, 400, "ValidationException");
        let expected =
            format!("Filters.Values must carry at least one value to filter {name:?} by");
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// GUARD on the table the test above derives its listing from: the crate's generated
/// `OPERATOR_VALUES` holds exactly the values the model declares for the enum
/// (`smithy_query(query="shape", shape="Operator")`: Equal, NotEqual, Contains), so the
/// one statement of the domain left in this crate is the model's.
#[test]
fn the_generated_operator_table_holds_exactly_the_modelled_values() {
    const DECLARED: &[&str] = &["Equal", "NotEqual", "Contains"];

    let mut generated = OPERATOR_VALUES.to_vec();
    generated.sort_unstable();
    let mut declared = DECLARED.to_vec();
    declared.sort_unstable();
    assert_eq!(
        generated, declared,
        "case the generated operator table: expected {declared:?}, got {generated:?}"
    );
}
