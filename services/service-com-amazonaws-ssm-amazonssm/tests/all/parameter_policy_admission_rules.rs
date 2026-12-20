// SPDX-License-Identifier: CC0-1.0

//! What a `Policies` document a `PutParameter` carries has to STATE, and the tier it needs.
//!
//! The rules under test:
//!
//! 1. **A policy states the attributes its own type is read by.** A policy acts on what its
//!    attributes say — the instant an expiration comes due, the period and unit a notification
//!    is raised at — so one that states no attribute map, or none of the attributes its type
//!    needs, configures nothing that could ever act and the write is refused.
//! 2. **A period is a count of whole units above zero.** The lead of a notification about an
//!    expiration and the period of one about an unchanged parameter are counts, so a figure
//!    that is no such count configures a notification that could never be raised.
//! 3. **A policy document is read in one published generation.** A policy stating another
//!    generation is refused for the version.
//! 4. **Policies are an advanced-tier feature.** Asking for a policy document at all — the
//!    empty document, which CLEARS the set, included — needs that tier.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.
//!
//! The rows of each table differ along what its rule generalises over: which attribute is
//! missing, which policy type states it, the form the figure is written in, and the tier the
//! request resolves to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// `PutParameter` of an advanced-tier parameter carrying `policies`.
async fn put_policies(
    router: &MultiServiceRouter,
    name: &str,
    policies: &Value,
) -> (u16, Value) {
    call(
        router,
        "PutParameter",
        &json!({
            "Name": name,
            "Type": "String",
            "Value": "a value",
            "Tier": "Advanced",
            "Policies": policies.to_string(),
        }),
    )
    .await
}

/// RULE 1 and RULE 3: a policy is read by its own attributes and in the one published
/// generation — a policy stating no attribute map, one missing the attribute its type needs,
/// or one stating another generation is refused `InvalidPolicyAttributeException`, and a
/// document whose policies state what they need is stored.
#[tokio::test]
async fn a_policy_states_the_attributes_its_type_is_read_by() {
    let router = router();

    // (case, the policy document, the message a refusal states, or `None` for a document that
    // is stored)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "an expiration stating no attribute map",
            json!([{ "Type": "Expiration", "Version": "1.0" }]),
            Some("Mandatory policy attribute Attributes is missing."),
        ),
        (
            "a notification stating no attribute map",
            json!([{ "Type": "NoChangeNotification", "Version": "1.0" }]),
            Some("Mandatory policy attribute Attributes is missing."),
        ),
        (
            "an expiration whose map states no instant",
            json!([{ "Type": "Expiration", "Version": "1.0", "Attributes": {} }]),
            Some("A valid Expiration policy must have an attribute of Timestamp."),
        ),
        (
            "a notification about an expiration stating no lead",
            json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Unit": "Days" } },
            ]),
            Some("Mandatory policy attribute Before is missing."),
        ),
        (
            "a no-change notification stating no period",
            json!([{ "Type": "NoChangeNotification", "Version": "1.0",
                     "Attributes": { "Unit": "Days" } }]),
            Some("Mandatory policy attribute After is missing."),
        ),
        (
            "a no-change notification stating no unit",
            json!([{ "Type": "NoChangeNotification", "Version": "1.0",
                     "Attributes": { "After": "2" } }]),
            Some("Mandatory policy attribute Unit is missing."),
        ),
        (
            "a policy stating a generation the service does not read",
            json!([{ "Type": "Expiration", "Version": "2.0",
                     "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" } }]),
            Some("Unsupported policy version."),
        ),
        (
            "every policy stating what its type is read by",
            json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": "2", "Unit": "Days" } },
            ]),
            None,
        ),
        (
            "a policy stating no generation at all, which is the one there is",
            json!([{ "Type": "Expiration",
                     "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" } }]),
            None,
        ),
    ];

    for (index, (case, policies, refusal)) in rows.into_iter().enumerate() {
        let name = format!("/PolicyAttributes/{index}");
        let (status, response) = put_policies(&router, &name, &policies).await;
        match refusal {
            Some(message) => {
                assert_eq!(
                    (status, error_code(&response), error_message(&response)),
                    (
                        400,
                        "InvalidPolicyAttributeException".to_string(),
                        message.to_string()
                    ),
                    "case {case:?}: expected 400 {message:?}, got {status} {response}"
                );
                // The refused write stored nothing: the name is still free for a create.
                let (status, read) =
                    call(&router, "GetParameter", &json!({ "Name": name })).await;
                assert_eq!(
                    (status, error_code(&read).as_str()),
                    (400, "ParameterNotFound"),
                    "case {case:?}: a refused put writes no parameter, got {status} {read}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: the document is stored, got {status} {response}"
            ),
        }
    }
}

/// RULE 2: the lead and the period a notification states are counts of whole units above zero,
/// whichever of the two attributes carries one and however the document spells the figure.
///
/// The rows differ along the attribute, the policy type that carries it and the form the value
/// is written in.
#[tokio::test]
async fn a_notification_period_is_a_count_above_zero() {
    let router = router();

    // (case, the attribute, the value as the document spells it, whether it is a count)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        ("a count of none", "Before", json!("0"), false),
        ("a count of several zeroes", "Before", json!("00"), false),
        ("a signed count", "Before", json!("-1"), false),
        ("a fraction of a unit", "Before", json!("1.5"), false),
        ("a count written as a word", "Before", json!("two"), false),
        ("an empty count", "Before", json!(""), false),
        ("a count with a space in it", "After", json!(" 2"), false),
        ("a count of none at the other attribute", "After", json!("0"), false),
        ("a count of one", "Before", json!("1"), true),
        ("a count as a JSON number", "Before", json!(6), true),
        ("a large count", "Before", json!("365"), true),
        ("a count at the other attribute", "After", json!("2"), true),
    ];

    for (index, (case, attribute, value, admitted)) in rows.into_iter().enumerate() {
        let policy_type = if attribute == "Before" {
            "ExpirationNotification"
        } else {
            "NoChangeNotification"
        };
        // An expiration notification is measured from the time an expiration sets, so the
        // document carries that expiration beside it.
        let mut policies = vec![json!({
            "Type": policy_type,
            "Version": "1.0",
            "Attributes": { attribute: value.clone(), "Unit": "Days" },
        })];
        if policy_type == "ExpirationNotification" {
            policies.insert(
                0,
                json!({
                    "Type": "Expiration",
                    "Version": "1.0",
                    "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" },
                }),
            );
        }
        let name = format!("/PolicyPeriod/{index}");
        let (status, response) = put_policies(&router, &name, &json!(policies)).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?} ({attribute}={value}): the count is admitted, got {status} \
                 {response}"
            );
        } else {
            let expected = format!("Attribute {attribute} must be a positive integer.");
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidPolicyAttributeException".to_string(),
                    expected.clone()
                ),
                "case {case:?} ({attribute}={value}): expected 400 {expected:?}, got {status} \
                 {response}"
            );
        }
    }
}

/// RULE 4: a policy document needs the advanced tier — the EMPTY document, which asks for the
/// parameter to carry none, included — and the refusal states the tier the caller has to ask
/// for.
///
/// The rows differ along the document the request carries and the tier it asks for.
#[tokio::test]
async fn a_policy_document_needs_the_advanced_tier() {
    let router = router();
    let expiration = json!([{ "Type": "Expiration", "Version": "1.0",
                              "Attributes": { "Timestamp": "2035-01-01T00:00:00.000Z" } }]);

    // (case, the tier the request asks for, the document it carries, whether it is served)
    let rows: Vec<(&str, Option<&str>, Value, bool)> = vec![
        ("a policy in the standard tier", Some("Standard"), expiration.clone(), false),
        ("a policy with no tier asked for", None, expiration.clone(), false),
        (
            "the empty document in the standard tier",
            Some("Standard"),
            json!([]),
            false,
        ),
        ("the empty document with no tier asked for", None, json!([]), false),
        ("a policy in the advanced tier", Some("Advanced"), expiration, true),
        ("the empty document in the advanced tier", Some("Advanced"), json!([]), true),
    ];

    for (index, (case, tier, policies, served)) in rows.into_iter().enumerate() {
        let name = format!("/PolicyTier/{index}");
        let mut body = json!({
            "Name": name,
            "Type": "String",
            "Value": "a value",
            "Policies": policies.to_string(),
        });
        if let Some(tier) = tier {
            body["Tier"] = json!(tier);
        }
        let (status, response) = call(&router, "PutParameter", &body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the advanced tier takes a policy document, got {status} \
                 {response}"
            );
        } else {
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: a policy document outside the advanced tier is refused, got \
                 {status} {response}"
            );
            let message = error_message(&response);
            assert!(
                message.contains("advanced-parameter tier"),
                "case {case:?}: the refusal states the tier to ask for, got {message:?}"
            );
        }
    }
}
