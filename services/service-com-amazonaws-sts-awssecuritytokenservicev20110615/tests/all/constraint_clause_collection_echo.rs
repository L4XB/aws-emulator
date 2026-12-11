// SPDX-License-Identifier: CC0-1.0

//! A constraint refusal quotes the COLLECTION the request carried, not a count of it.
//!
//! RULE: an AWS constraint message states the value the caller submitted between its quotes —
//! `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint:
//! <requirement>` — and for a clause about a LIST member's own `@length` that value is the
//! list, rendered the way a list renders: `[<element>, …]`, each element of a list of
//! structures rendered as `<ShapeName>(<member>=<value>, …)`. The framework's own walk stores
//! a count summary there (`<n> items`), which no caller ever sent, so a client that compares
//! or logs AWS's clause sees a value it never submitted.
//!
//! The rows differ along what the rule generalises over: the element TYPE of the list (a
//! structure of two members, and a plain string), which bound it broke, and the operation that
//! carries the member. Every call goes over the awsQuery wire through the same
//! `MultiServiceRouter` the emulator serves with.

use super::sts_sessions::{call, element, emulator, member, seed_demo_role, LONG_TERM_KEY};

/// The error code STS answers a constraint violation with, and the status it carries.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// The published maxima of the two list members driven below: `ProvidedContextsListType` is
/// `@length` 1..5 and `tagKeyListType` 0..50 (this service's model).
const MAX_PROVIDED_CONTEXTS: usize = 5;
const MAX_TRANSITIVE_TAG_KEYS: usize = 50;

/// RULE: a clause about a list member's own `@length` quotes the list the request carried.
#[tokio::test]
async fn a_list_member_s_constraint_clause_quotes_the_list_the_request_carried() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);

    // One context per position, each carrying both halves, so the rendering spans a structure
    // of two members; one more than the member admits, so the clause about the list fires.
    let provider = "arn:aws:iam::aws:contextProvider/IdentityCenter";
    let contexts: Vec<(String, String)> = (1..=MAX_PROVIDED_CONTEXTS + 1)
        .map(|position| (provider.to_string(), format!("assertion-{position}")))
        .collect();
    let mut params = vec![
        ("RoleArn", role_arn.clone()),
        ("RoleSessionName", "contexts".to_string()),
    ];
    for (position, (provider_arn, assertion)) in contexts.iter().enumerate() {
        params.push((
            Box::leak(
                format!("ProvidedContexts.member.{}.ProviderArn", position + 1).into_boxed_str(),
            ),
            provider_arn.clone(),
        ));
        params.push((
            Box::leak(
                format!("ProvidedContexts.member.{}.ContextAssertion", position + 1)
                    .into_boxed_str(),
            ),
            assertion.clone(),
        ));
    }
    let rendered = contexts
        .iter()
        .map(|(provider_arn, assertion)| {
            format!("ProvidedContext(providerArn={provider_arn}, contextAssertion={assertion})")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let expected = format!(
        "1 validation error detected: Value '[{rendered}]' at 'providedContexts' failed to \
         satisfy constraint: Member must have length less than or equal to \
         {MAX_PROVIDED_CONTEXTS}"
    );

    let case = "one more context than the member admits";
    let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
    assert_eq!(
        (status, element(&body, "Code").as_deref()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case {case:?}: expected a constraint refusal, got {status} {body}"
    );
    let stated = super::malformed_session_policy::decode_xml_text(&member(case, &body, "Message"));
    assert_eq!(
        stated, expected,
        "case {case:?}: expected the submitted list between the quotes, got {stated:?}"
    );
}

/// RULE: the same clause quotes a list of SCALARS as the elements themselves.
#[tokio::test]
async fn a_scalar_list_member_s_constraint_clause_quotes_its_elements() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);

    // One more transitive tag key than a session may carry, each key distinct.
    let keys: Vec<String> = (1..=MAX_TRANSITIVE_TAG_KEYS + 1)
        .map(|position| format!("key{position:03}"))
        .collect();
    let mut params = vec![
        ("RoleArn", role_arn.clone()),
        ("RoleSessionName", "keys".to_string()),
    ];
    for (position, key) in keys.iter().enumerate() {
        params.push((
            Box::leak(format!("TransitiveTagKeys.member.{}", position + 1).into_boxed_str()),
            key.clone(),
        ));
    }
    let expected = format!(
        "1 validation error detected: Value '[{}]' at 'transitiveTagKeys' failed to satisfy \
         constraint: Member must have length less than or equal to {MAX_TRANSITIVE_TAG_KEYS}",
        keys.join(", ")
    );

    let case = "one more transitive tag key than a session may carry";
    let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
    assert_eq!(
        (status, element(&body, "Code").as_deref()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case {case:?}: expected a constraint refusal, got {status} {body}"
    );
    let stated = super::malformed_session_policy::decode_xml_text(&member(case, &body, "Message"));
    assert_eq!(
        stated, expected,
        "case {case:?}: expected the submitted list between the quotes, got {stated:?}"
    );
}
