// SPDX-License-Identifier: CC0-1.0

//! The trust-policy document a SERVICE-LINKED role carries: the one IAM COMPOSES for the
//! linked service, and the one the account HOLDS for it afterwards.
//!
//! A role's `AssumeRolePolicyDocument` is opaque TEXT a client round-trips, hashes and diffs
//! (`policyDocumentType` constrains the characters and nothing else), and for a
//! service-linked role that text is not the caller's: "the trust policy … is composed by
//! AWS", so IAM writes the one statement that lets the linked service assume the role
//! ([`composed_service_linked_role_trust_policy`]) and the request contributes nothing but
//! the service principal.
//!
//! The two readings this module answers are the same two every write of a trust document
//! answers, and they differ for exactly the reason they differ there
//! ([`super::created_role_report`]):
//!
//! * the document as it was WRITTEN is what the create answers, because a create restates
//!   the document it was handed — and for this role IAM is the party that handed it over;
//! * the document the account HOLDS is that text RENDERED ([`super::stored_trust_policy`]):
//!   the whitespace between its JSON tokens gone, its statement's elements in the order a
//!   held policy states them, and each one-element string-or-array element written as its
//!   string. That rendering is what every later read of the role reports — `GetRole`,
//!   `ListRoles`, `UpdateRoleDescription`, the instance-profile readers — exactly as it is
//!   for a trust policy a caller submitted.
//!
//! RECORDED behaviour (the wire corpus `simparity-wire-aws-v1`, the service-linked-role
//! fixtures): `CreateServiceLinkedRole` answers the composed text — a space after each `:`
//! and `,`, the statement stating its `Action` first and naming no `Sid`, and both the action
//! and the service principal written as one-element ARRAYS — while a later `GetRole` of that
//! same role reports the compact text with both of them scalars and the statement's elements
//! in the held order. One document, the two forms a trust document is always answered in.

use super::*;

/// The trust policy IAM COMPOSES for the service-linked role of `service_principal`: the one
/// statement that lets the linked service assume the role, as the call that creates such a
/// role answers it.
///
/// The statement states the action it allows first, names no `Sid`, and writes both the
/// action and the service principal as one-element ARRAYS, with a space after each `:` and
/// `,` between the JSON tokens — `{"Action": ["sts:AssumeRole"], …, "Principal": {"Service":
/// ["<service principal>"]}}`. The PRINCIPAL is written by the JSON serializer, so a value
/// carrying a quote or a backslash is escaped rather than breaking the document; everything
/// else is fixed text, because the document is IAM's and not the request's.
#[must_use]
pub fn composed_service_linked_role_trust_policy(service_principal: &str) -> String {
    let principal = ::serde_json::Value::String(service_principal.to_string()).to_string();
    format!(
        "{{\"Version\": \"{POLICY_LANGUAGE_VERSION}\", \"Statement\": \
         [{{\"Action\": [\"sts:AssumeRole\"], \"Effect\": \"Allow\", \
         \"Principal\": {{\"Service\": [{principal}]}}}}]}}"
    )
}

/// The trust policy the ACCOUNT HOLDS for the service-linked role of `service_principal`:
/// the document IAM composed for it ([`composed_service_linked_role_trust_policy`]),
/// RENDERED as every held trust policy is ([`super::stored_trust_policy`]).
///
/// The ONE reading of the question, so the record a create writes, the record a service keeps
/// provisioned and every projection of either report one text — and the one rendering, so a
/// client that reads this document back and puts it somewhere else sees it spelled the way
/// IAM spells every trust document it holds.
#[must_use]
pub fn service_linked_role_trust_policy(service_principal: &str) -> String {
    stored_trust_policy(&composed_service_linked_role_trust_policy(service_principal))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the composed document is the one statement that lets the linked service assume
    /// the role, with its action and its service principal written as one-element arrays and
    /// a space after each `:` and `,`; the HELD document is that text rendered — compact,
    /// its elements in the held order, both of those values scalars.
    #[test]
    fn a_service_linked_role_holds_the_rendering_of_the_document_iam_composed() {
        // The rows differ along what the rule generalises over: which service the role is
        // linked to, how many labels its principal carries, and a principal carrying a
        // character the JSON serializer has to escape.
        for (case, principal) in [
            ("a service whose principal is one label", "autoscaling.amazonaws.com"),
            ("another service's principal", "elasticbeanstalk.amazonaws.com"),
            (
                "a principal carrying a service feature label",
                "dynamodb.application-autoscaling.amazonaws.com",
            ),
            ("a principal carrying a quote", "qu\"ote.amazonaws.com"),
        ] {
            let composed = composed_service_linked_role_trust_policy(principal);
            let expected_composed = format!(
                "{{\"Version\": \"2012-10-17\", \"Statement\": [{{\"Action\": \
                 [\"sts:AssumeRole\"], \"Effect\": \"Allow\", \"Principal\": {{\"Service\": \
                 [{}]}}}}]}}",
                ::serde_json::Value::String(principal.to_string())
            );
            assert_eq!(
                composed, expected_composed,
                "case {case:?}: expected {expected_composed:?}, got {composed:?}"
            );

            let held = service_linked_role_trust_policy(principal);
            let expected_held = format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"Service\":{}}},\"Action\":\"sts:AssumeRole\"}}]}}",
                ::serde_json::Value::String(principal.to_string())
            );
            assert_eq!(
                held, expected_held,
                "case {case:?}: expected {expected_held:?}, got {held:?}"
            );
            // The held form is the rendering of the composed one, and a rendering of what it
            // produced returns it unchanged, so a client that puts the document back stores
            // the same text again.
            assert_eq!(
                stored_trust_policy(&held),
                held,
                "case {case:?}: the held document must be a fixed point, got {held:?}"
            );
        }
    }

    /// RULE, continued: a principal is a DNS-style name, so a differently-cased spelling
    /// names the same service — and the document names the principal the request spelled,
    /// since IAM composes the statement around the value it was given.
    #[test]
    fn the_composed_document_names_the_principal_it_was_given() {
        let principal = "autoscaling.amazonaws.com";
        let shouted = principal.to_uppercase();
        let document = service_linked_role_trust_policy(&shouted);
        assert!(
            document.contains(&shouted),
            "case {shouted:?}: the document must name the principal, got {document:?}"
        );
    }
}
