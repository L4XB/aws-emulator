// SPDX-License-Identifier: CC0-1.0

//! Which ACTIONS a role's trust policy may grant.
//!
//! A role's trust policy is the resource-based policy attached to the role, and what it
//! governs is taking on that role: the only actions it may name are the STS role-session
//! actions ([`TRUST_POLICY_ACTIONS`]) — a statement naming anything else describes a grant a
//! trust policy cannot carry, so IAM refuses the write with the modelled
//! `MalformedPolicyDocumentException` ([`TRUST_POLICY_FOREIGN_ACTION`]) and the role keeps
//! the document it had.
//!
//! This is the ONE definition of the rule, shared by both operations that write the member
//! (`CreateRole` and `UpdateAssumeRolePolicy`), so a document one of them refuses is refused
//! by the other. It is read AFTER the clause that holds every action to naming its vendor
//! (`::service_common::iam_policy::states_unprefaced_action_or_condition`), which is about
//! the FORM of an action rather than about which actions this document class may name.
//!
//! Each named action is read as the policy language reads one: a pattern whose `*` stands
//! for any run of characters and whose `?` stands for one, compared case-insensitively as
//! IAM compares action names — the tree's one wildcard comparison
//! (`::service_common::iam_authorization::wildcard_match`). So a document naming the family
//! through a wildcard (`sts:*`) names actions of it and is admitted, while one naming
//! another service's action, or an STS action that is not a role-session one, is not. Both
//! action spellings are read, through the shared walk of a document's actions
//! (`::service_common::iam_policy::action_values`), and a document whose statements name no
//! action names none outside the family.

/// The actions a role's trust policy may grant: STS's role-session actions — taking on the
/// role in each of the three ways STS offers (`sts:AssumeRole` and its SAML and web-identity
/// forms), tagging the session it mints, setting that session's source identity, and setting
/// the context an identity-aware session carries.
pub const TRUST_POLICY_ACTIONS: [&str; 6] = [
    ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION,
    "sts:AssumeRoleWithSAML",
    "sts:AssumeRoleWithWebIdentity",
    "sts:TagSession",
    "sts:SetSourceIdentity",
    "sts:SetContext",
];

/// The fixed sentence IAM refuses a trust policy naming an action outside
/// [`TRUST_POLICY_ACTIONS`] with: it names neither the statement, nor the action, nor the
/// member that carried the document.
pub const TRUST_POLICY_FOREIGN_ACTION: &str =
    "AssumeRole policy may only specify STS AssumeRole actions.";

/// Whether any statement of `document` names an action outside [`TRUST_POLICY_ACTIONS`].
pub fn trust_policy_states_foreign_action(document: &str) -> bool {
    ::service_common::iam_policy::action_values(document)
        .iter()
        .any(|named| !names_trust_policy_action(named))
}

/// Whether one action element entry names an action of [`TRUST_POLICY_ACTIONS`], read as the
/// policy language reads an action: a pattern, compared case-insensitively.
fn names_trust_policy_action(named: &str) -> bool {
    TRUST_POLICY_ACTIONS
        .iter()
        .any(|action| ::service_common::iam_authorization::wildcard_match(named, action, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trust policy with one statement naming `action`, written as a client sends one.
    fn document(action: &str) -> String {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{{\"Service\":\"ec2.amazonaws.com\"}},\"Action\":{action}}}]}}"
        )
    }

    /// RULE: a trust policy may name only the STS role-session actions, in whatever form the
    /// policy language names an action.
    #[test]
    fn only_the_sts_role_session_actions_are_admitted() {
        // Rows differ along what the rule generalises over: which action is named, the form
        // the element takes (one string or a list), the casing, the wildcards the language
        // admits, and the spelling of the element.
        let rows: [(&str, String, bool); 14] = [
            ("the assume itself", document("\"sts:AssumeRole\""), false),
            (
                "the SAML form of the assume",
                document("\"sts:AssumeRoleWithSAML\""),
                false,
            ),
            (
                "the whole family as a list",
                document(
                    "[\"sts:AssumeRole\",\"sts:AssumeRoleWithWebIdentity\",\"sts:TagSession\",\
                     \"sts:SetSourceIdentity\",\"sts:SetContext\"]",
                ),
                false,
            ),
            (
                "the family named through a service wildcard",
                document("\"sts:*\""),
                false,
            ),
            (
                "the family named through a prefix wildcard",
                document("\"sts:AssumeRole*\""),
                false,
            ),
            ("every action", document("\"*\""), false),
            (
                "an action named in another casing",
                document("\"STS:assumerole\""),
                false,
            ),
            (
                "another service's action",
                document("\"s3:GetObject\""),
                true,
            ),
            (
                "another service's actions, by wildcard",
                document("\"iam:*\""),
                true,
            ),
            (
                "an STS action that is no role-session one",
                document("\"sts:GetCallerIdentity\""),
                true,
            ),
            (
                "another service's action beside the assume",
                document("[\"sts:AssumeRole\",\"s3:GetObject\"]"),
                true,
            ),
            (
                "the complement spelling naming another service's action",
                r#"{"Statement":[{"Effect":"Deny","Principal":{"AWS":"*"},"NotAction":"s3:*"}]}"#
                    .to_string(),
                true,
            ),
            (
                "a statement naming no action at all",
                r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":"*"}}]}"#.to_string(),
                false,
            ),
            (
                "a document that is no policy",
                "not a policy at all".to_string(),
                false,
            ),
        ];

        for (case, text, expected) in rows {
            let foreign = trust_policy_states_foreign_action(&text);
            assert_eq!(
                foreign, expected,
                "case {case:?}: expected {expected}, got {foreign} for {text}"
            );
        }
    }
}
