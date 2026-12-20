// SPDX-License-Identifier: CC0-1.0

//! The values a clause ENUMERATES for an enumerated type this endpoint publishes a set for
//! of its own, as rule 7 of [`super`] states it.
//!
//! [`super`] owns the sentence — which clauses a refusal states, the member each names and
//! the requirement each states — and this module owns one input to it: the value set an
//! enum clause lists. A shipped model is a SNAPSHOT of the service, and the set the service
//! ENUMERATES is its own: a snapshot may name a value the endpoint does not publish, and an
//! endpoint may publish one the snapshot has not caught up with, in an order neither shares.
//! A caller corrects its request from the enumeration, so the enumeration has to be the
//! endpoint's.
//!
//! WHAT IS AND IS NOT DECIDED HERE: only the SENTENCE. Which values a member ADMITS is the
//! model's, walked by the framework, so a value this module lists and the shipped enum does
//! not is still refused, and one the enum declares and this module does not list is still
//! accepted — the published set is what the refusal NAMES, never what it accepts. Each set
//! is the service's own datum and therefore lives beside the resource it belongs to in
//! [`crate::state`]; this module only reaches for it.
//!
//! KEYED BY THE MEMBER THAT TARGETS THE TYPE, not by the set a violation reports: two
//! enumerated types of this model declare overlapping values
//! (`PaymentCredentialProviderVendorType` and `PaymentConnectorType`, which declares every
//! vendor plus `AwsBilling`), so the reported set cannot tell them apart, while the member a
//! value arrived at can. Every member targeting a listed type is listed, so one type is
//! enumerated alike in every operation that carries it rather than only in the one a report
//! happened to cite.
//!
//! THE ORDER the values are listed in is a second, separate input, and it belongs to EVERY
//! enumerated type of this model rather than to a listed one: see [`enumerated`].

use std::collections::HashMap;
use std::sync::LazyLock;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{self, EnumTrait, Violation, ViolationKind};

use super::constraint_trait;

/// `violation` with an enumerated type's values as this endpoint ENUMERATES them: the
/// values the model declares, in the order this endpoint's own table of them is walked, and
/// then the set it publishes for the type where it publishes one ([`restated`]).
///
/// THE ORDER is NOT the order the model declares an enum's members in, and it is a property
/// of the TYPE rather than of a member or an operation: this endpoint holds a type's
/// admissible values in a hash table keyed on each value's own text and enumerates the
/// table, so a clause lists them by ascending bucket, a bucket holding two values reading
/// the later-declared one first
/// (`service_common::validation_message::in_hashed_enum_order`, the tree's one derivation of
/// that walk — nothing here re-derives it).
///
/// Attested by the recorded refusals of four different types of this endpoint, no two of
/// which the model declares in the order the refusal lists:
///
/// * `SecretSourceType`, declared `[MANAGED, EXTERNAL]` and listed `[EXTERNAL, MANAGED]`;
/// * `PaymentCredentialProviderVendorType`, whose published three vendors
///   ([`crate::state::PUBLISHED_PAYMENT_VENDORS`]) are listed `[Stripe, CoinbaseCDP,
///   StripePrivy]` where the model declares `CoinbaseCDP` ahead of `Stripe`;
/// * `PaymentsAuthorizerType`, declared `[CUSTOM_JWT, AWS_IAM]` and listed `[AWS_IAM,
///   CUSTOM_JWT]`;
/// * `DatasetSchemaType`, declared `[AGENTCORE_EVALUATION_PREDEFINED_V1,
///   AGENTCORE_EVALUATION_SIMULATED_V1, THIRD_PARTY_EVALUATION_V1]` and listed with the
///   SIMULATED schema first.
///
/// The order is taken over the values the MODEL declares and the published set stated after
/// it: a published family states the values its own constant lists, in that constant's order
/// ([`restated`]). Those two inputs cannot disagree —
/// [`tests::every_published_set_is_listed_in_this_endpoints_own_order`] pins each published
/// constant as the values this same table walk reaches over the type's DECLARED values,
/// narrowed to the ones the endpoint publishes, which is how a published set of three of five
/// vendors comes to be listed with the later-declared of two values that share a bucket
/// first. Only the sentence is touched either way: which values a member ADMITS is still the
/// model's, walked by the framework.
pub(super) fn enumerated(violation: &Violation) -> Violation {
    restated(&service_common::validation_message::in_hashed_enum_order(
        violation,
    ))
}

/// `violation` with an enumerated type's value set listed as this endpoint publishes it,
/// and every other violation — and every enum this module publishes no set for — returned
/// unchanged.
///
/// The CLAUSE stays [`super`]'s: only the values that go into it move, so the member path,
/// the echoed value and the requirement's wording keep coming from the one place that
/// writes them.
fn restated(violation: &Violation) -> Violation {
    let mut restated = violation.clone();
    if matches!(violation.kind, ViolationKind::EnumValue(_)) {
        if let Some(published) = PUBLISHED.get(violation.path.as_str()) {
            restated.kind = ViolationKind::EnumValue(
                published.iter().map(|value| (*value).to_string()).collect(),
            );
        }
    }
    restated
}

/// The published value set of every member that targets a type this endpoint publishes one
/// for, keyed by the member path the framework's walk reports a violation at.
///
/// Built once off the generated schemas: a member [`PUBLISHED_MEMBERS`] names and the model
/// attaches no enumerated set to is left OUT, so a member renamed or retargeted upstream
/// cannot silently take a published set with it — the framework's own clause stands
/// instead, which is the fail-safe direction.
static PUBLISHED: LazyLock<HashMap<String, &'static [&'static str]>> = LazyLock::new(|| {
    PUBLISHED_MEMBERS
        .iter()
        .filter(|(schema, member_name, _)| declared_values(schema, member_name).is_some())
        .map(|(_, member_name, published)| (constraints::path::member(member_name), *published))
        .collect()
});

/// Every member of this model that targets an enumerated type this endpoint publishes a
/// value set of its own for: the shape that declares the member, the member's name as the
/// wire spells it, and the values published for the type it targets.
///
/// The shape is named because the declared set is reachable only THROUGH a member: codegen
/// attaches the target type's constraint to each member that targets it, and a member schema
/// carries no link to the schema of the shape it targets.
///
/// Source for the member list of `PaymentCredentialProviderVendorType`:
/// `smithy_query(query="shape",shape="CreatePaymentCredentialProviderRequest,\
/// UpdatePaymentCredentialProviderRequest")` — the two requests of this model that carry
/// `credentialProviderVendor`, which is the only member targeting that type.
///
/// Source for the member list of `SecretSourceType`:
/// `smithy_query(query="shape",shape="CreateApiKeyCredentialProviderRequest,\
/// UpdateApiKeyCredentialProviderRequest")` — the two requests that carry
/// `apiKeySecretSource` as a member of their own. Every other member of this model that
/// targets the type is declared inside a UNION (the payment and OAuth2 provider
/// configurations), which the boundary walk does not reach at all — the handler enforcing
/// such a member words its own refusal — so there is no clause of theirs to restate.
static PUBLISHED_MEMBERS: &[(&Schema, &str, &[&str])] = &[
    (
        crate::ops::types::CREATE_PAYMENT_CREDENTIAL_PROVIDER_INPUT_SCHEMA,
        "credentialProviderVendor",
        crate::state::PUBLISHED_PAYMENT_VENDORS,
    ),
    (
        crate::ops::types::UPDATE_PAYMENT_CREDENTIAL_PROVIDER_INPUT_SCHEMA,
        "credentialProviderVendor",
        crate::state::PUBLISHED_PAYMENT_VENDORS,
    ),
    (
        crate::ops::types::CREATE_API_KEY_CREDENTIAL_PROVIDER_INPUT_SCHEMA,
        "apiKeySecretSource",
        crate::state::PUBLISHED_SECRET_SOURCES,
    ),
    (
        crate::ops::types::UPDATE_API_KEY_CREDENTIAL_PROVIDER_INPUT_SCHEMA,
        "apiKeySecretSource",
        crate::state::PUBLISHED_SECRET_SOURCES,
    ),
];

/// The value set the member `member_name` of `schema` admits, as the MODEL's own schema
/// carries it, or `None` when the model declares no such member or attaches no enumerated
/// set to it.
fn declared_values(schema: &'static Schema, member_name: &str) -> Option<&'static [&'static str]> {
    let member = schema
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name() == Some(member_name))?;
    Some(constraint_trait::<EnumTrait>(member.traits()?, &EnumTrait::TRAIT_ID)?.values)
}

#[cfg(test)]
mod tests {
    //! What a published set has to be true of, read off the model rather than off a
    //! request. The end-to-end half — which operation enumerates which set — is
    //! `tests/all/payment_vendor_value_set.rs`.

    use super::*;

    /// One violation at `path` over the value set `admitted`, as the validating walk reports
    /// one.
    fn enum_violation(path: &str, admitted: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                admitted.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotARealPaymentVendor".to_string()),
            sensitive: false,
        }
    }

    /// The values one violation lists, which is what its clause enumerates.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enum violation, got {other:?}"),
        }
    }

    /// A published set names only values of the TYPE: every value the clause enumerates is
    /// one the shipped enum declares, so a caller correcting its request from the
    /// enumeration never reads a value the walk would refuse it for.
    #[test]
    fn a_published_set_names_only_values_the_model_declares() {
        for (schema, member_name, published) in PUBLISHED_MEMBERS {
            let declared = declared_values(schema, member_name)
                .expect("the model declares the member and its value set");
            for value in *published {
                assert!(
                    declared.contains(value),
                    "case {member_name:?}: the published set {published:?} must name only \
                     declared values, and names {value:?}, which {declared:?} does not"
                );
            }
        }
    }

    /// Every member that targets a published type reaches the catalog, whichever operation
    /// declares it: the set belongs to the type, not to the operation that carried the
    /// value.
    #[test]
    fn every_published_member_states_the_published_set() {
        for (schema, member_name, published) in PUBLISHED_MEMBERS {
            let path = constraints::path::member(member_name);
            let declared = declared_values(schema, member_name)
                .expect("the model declares the member and its value set");
            let moved = restated(&enum_violation(&path, declared));
            let expected: Vec<String> =
                published.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                listed(&moved),
                expected,
                "case {member_name:?}: expected the published set {published:?}, got {:?}",
                listed(&moved)
            );
            assert_eq!(
                (moved.path.as_str(), moved.value.as_deref()),
                (path.as_str(), Some("NotARealPaymentVendor")),
                "case {member_name:?}: the member and the echoed value must be kept"
            );
        }
    }

    /// A violation at any other member, and of any other class, is passed through: only a
    /// published type's enumeration moves.
    #[test]
    fn every_other_violation_is_passed_through() {
        let rows = [
            (
                // `PaymentConnectorType`'s member, declared with the SAME values as the
                // vendor type and published for by nothing here.
                "another enumerated type declared with the same values",
                enum_violation("type", &["CoinbaseCDP", "StripePrivy"]),
            ),
            (
                "an enum at a member no published type reaches",
                enum_violation("credentialProviderVendorType", &["CoinbaseCDP"]),
            ),
            (
                "a @pattern at a published member",
                Violation {
                    path: "credentialProviderVendor".to_string(),
                    kind: ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_string()),
                    value: Some("not a vendor".to_string()),
                    sensitive: false,
                },
            ),
            (
                "an absent required member",
                Violation {
                    path: "credentialProviderVendor".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
        ];
        for (case, violation) in rows {
            let moved = restated(&violation);
            assert_eq!(
                moved, violation,
                "case {case:?}: expected the violation passed through unchanged, got {moved:?}"
            );
        }
    }

    /// RULE 7's ORDER: an enumerated type's values reach a clause in the order this endpoint
    /// enumerates them — its own table of those values, walked by ascending bucket — rather
    /// than in the order the shipped model declares them, and a type this endpoint publishes
    /// a set for is enumerated as that set publishes it.
    ///
    /// The rows are the four types of this endpoint whose enumerations are attested (see
    /// [`super::enumerated`]), and they span what the order generalises over: a set of two
    /// values and two of three, a published subset of a larger declaration, and values that
    /// share a long prefix (the two AgentCore evaluation schemas).
    #[test]
    fn an_enumerated_type_is_enumerated_in_this_endpoints_own_order() {
        // (case, the member path the walk reports, the values the MODEL declares there, the
        // values a clause enumerates). Sources: `smithy_query(query="shape",
        // shape="SecretSourceType,PaymentCredentialProviderVendorType,\
        // PaymentsAuthorizerType,DatasetSchemaType")`.
        let rows: [(&str, &str, &[&str], &[&str]); 4] = [
            (
                "an API key provider's secret source",
                "apiKeySecretSource",
                &["MANAGED", "EXTERNAL"],
                &["EXTERNAL", "MANAGED"],
            ),
            (
                "a payment provider's vendor, whose published set is three of the five \
                 declared",
                "credentialProviderVendor",
                &[
                    "CoinbaseCDP",
                    "StripePrivy",
                    "Stripe",
                    "PayPal",
                    "AmazonPay",
                ],
                &["Stripe", "CoinbaseCDP", "StripePrivy"],
            ),
            (
                "a payment manager's authorizer type",
                "authorizerType",
                &["CUSTOM_JWT", "AWS_IAM"],
                &["AWS_IAM", "CUSTOM_JWT"],
            ),
            (
                "a dataset's schema type",
                "schemaType",
                &[
                    "AGENTCORE_EVALUATION_PREDEFINED_V1",
                    "AGENTCORE_EVALUATION_SIMULATED_V1",
                    "THIRD_PARTY_EVALUATION_V1",
                ],
                &[
                    "AGENTCORE_EVALUATION_SIMULATED_V1",
                    "AGENTCORE_EVALUATION_PREDEFINED_V1",
                    "THIRD_PARTY_EVALUATION_V1",
                ],
            ),
        ];
        for (case, path, declared, expected) in rows {
            let reported = enum_violation(path, declared);
            let enumerated = super::enumerated(&reported);
            let actual = listed(&enumerated);
            let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the values enumerated as {expected:?}, got {actual:?}"
            );
            assert_eq!(
                (enumerated.path.as_str(), enumerated.value.as_deref()),
                (reported.path.as_str(), reported.value.as_deref()),
                "case {case:?}: the member and the echoed value must be kept, got \
                 {enumerated:?}"
            );
        }
    }

    /// The two inputs rule 7 composes agree: each PUBLISHED set is the values this
    /// endpoint's own table reaches over the type's DECLARED values, narrowed to the ones the
    /// endpoint publishes — so a published set is stated in the order that table walks it
    /// rather than in an order of its own, and the collision case is a published set's own
    /// (`Stripe` and `CoinbaseCDP` share a bucket, which is read from the later-declared
    /// value).
    ///
    /// Read off the model and the published constants rather than off a request: the order
    /// itself is `service_common::validation_message::hashed_enum_order`'s, and this pins
    /// that the constants are written in it.
    #[test]
    fn every_published_set_is_listed_in_this_endpoints_own_order() {
        for (schema, member_name, published) in PUBLISHED_MEMBERS {
            let declared = declared_values(schema, member_name)
                .expect("the model declares the member and its value set");
            let walked: Vec<&str> =
                service_common::validation_message::hashed_enum_order(declared)
                    .into_iter()
                    .filter(|value| published.contains(value))
                    .collect();
            assert_eq!(
                walked,
                *published,
                "case {member_name:?}: the published set must be written in the order this \
                 endpoint's table walks {declared:?}, which is {walked:?}"
            );
        }
    }
}
