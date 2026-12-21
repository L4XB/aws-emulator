// SPDX-License-Identifier: CC0-1.0

//! Where the AUTHORIZATION DETAIL of an assume this service refused is filed, and the clause
//! that points the refused caller at it.
//!
//! An assume this service will not perform is a DECISION, stated in the sentence naming the
//! principal that signed, the action it asked to perform and the role ARN the request
//! addressed ([`crate::state::not_authorized_message`]). ONE class of such a refusal says it a
//! second time, in the pointer at the record of that decision — the console address it can be
//! read at, and the API to read it from, both naming the authorization id it is filed under.
//! "Supported services include an authorization ID in the access denied error message. Pass
//! that ID to this operation to retrieve the details"
//! (`GetRequestAuthorizationDetails`): the id is how a caller, or a support tool acting for it,
//! gets from a refusal to WHICH clause withheld the call — which is exactly what that one class
//! leaves to be found out, because a grant of the very call it asked for was read and a
//! `Condition` on it did not hold.
//!
//! Nothing of that record or of that clause is this service's own:
//!
//! * the record is filed through the IAM service's own seam
//!   (`state::authorization::details::record_denial`), into the store the service that SERVES
//!   `GetRequestAuthorizationDetails` owns — so the id this service hands out resolves through
//!   the operation the message names, and no second copy of the record exists;
//! * the clause is the tree's ONE wording of such a pointer
//!   ([`::service_common::iam_authorization::authorization_details_pointer`]), so this
//!   service's refusal reads exactly as the identity service's own does.
//!
//! What this service does NOT decide is the CONSOLE the clause names: the record is the identity
//! service's to serve, so the clause addresses the console that service's own refusals address
//! (`iam::state::authorization::details::pointer_clause`) — the one console of the partition's
//! authorization details, whatever Region the refused request was addressed in. One record, one
//! console, one wording.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

use super::SessionPolicies;

/// What this service decided about the assume it is refusing, as the record of that decision is
/// built from it.
///
/// Every member is a fact of the request and of the documents the decision was read from, so
/// the record names nothing this service invented for it.
#[derive(Debug)]
pub struct Decided<'a> {
    /// The ARN of the principal the request speaks for, as the refusal names it.
    pub principal: &'a str,
    /// The IAM identity whose own documents are in force on that principal: the identity
    /// itself for a long-term key, and the ROLE for a session of it
    /// ([`crate::state::Caller::identity_policies_arn`]).
    pub identity: &'a str,
    /// The IAM action the decision was made on, which for an assume refused on the role's
    /// trust policy is the action that policy was asked about.
    pub action: &'a str,
    /// The ARN the decision was made against: the role as the account holds it.
    pub resource: &'a str,
    /// The condition context the decision was made in, as the handler assembled it — which is
    /// what the clause that withheld the grant was decided from.
    pub context: &'a [(String, String)],
    /// Whether a statement about the request explicitly DENIED it, as against nothing granting
    /// it — the two effects the record of a refused decision tells apart.
    pub explicit_deny: bool,
    /// How many session policy documents scoped the credential the refused request was signed
    /// with ([`session_policy_count`]).
    pub session_policies: usize,
}

/// How many session policy documents scoped a credential: the inline document its mint passed,
/// each managed session policy that mint named, and each scope-down layer a later call narrowed
/// it with.
///
/// What the record reports as the session policies the decision was made against; a long-term
/// access key, which no mint scoped, counts none.
#[must_use]
pub fn session_policy_count(policies: &SessionPolicies) -> usize {
    usize::from(policies.inline.is_some())
        + policies.managed_arns.len()
        + policies.scope_downs.len()
}

/// File the detail of `decided` and answer the clause the refusal closes with, or `None` where
/// there is no store to file it in — an engine this emulator's IAM records cannot be reached
/// through, where no detail exists for a caller to read and the refusal therefore hands out no
/// id for one.
pub fn pointer_at_the_detail<Eng: Send + Sync + 'static>(
    engine: &Eng,
    decided: &Decided<'_>,
) -> Option<String> {
    let store = iam_store::service_state(engine)?;
    let authorization_id = {
        let store = store.lock();
        iam_store::authorization::details::record_denial(
            &store,
            &iam_store::authorization::details::DecidedRequest {
                principal: decided.principal,
                identity: decided.identity,
                action: decided.action,
                resource: decided.resource,
                context: decided.context,
                explicit_deny: decided.explicit_deny,
                // An assume is decided on the role's trust policy and on the documents in
                // force on the caller, and on no permissions boundary of either.
                boundary: None,
                session_policies: decided.session_policies,
            },
        )
    };
    Some(iam_store::authorization::details::pointer_clause(
        &authorization_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the session policies the record reports are the documents that scoped the
    /// credential — the mint's own inline document, each managed policy it named and each
    /// scope-down layer appended since.
    #[test]
    fn the_session_policy_count_is_every_document_that_scoped_the_credential() {
        // (case, the scope, how many documents it holds) — the rows differ in WHICH kind of
        // scoping document the credential carries and how many.
        let rows: Vec<(&str, SessionPolicies, usize)> = vec![
            ("a credential no mint scoped", SessionPolicies::default(), 0),
            (
                "an inline session policy alone",
                SessionPolicies {
                    inline: Some("{}".to_string()),
                    ..SessionPolicies::default()
                },
                1,
            ),
            (
                "two managed session policies",
                SessionPolicies {
                    managed_arns: vec![
                        "arn:aws:iam::000000000000:policy/one".to_string(),
                        "arn:aws:iam::000000000000:policy/two".to_string(),
                    ],
                    ..SessionPolicies::default()
                },
                2,
            ),
            (
                "an inline document and three scope-down layers",
                SessionPolicies {
                    inline: Some("{}".to_string()),
                    scope_downs: vec!["{}".to_string(), "{}".to_string(), "{}".to_string()],
                    ..SessionPolicies::default()
                },
                4,
            ),
        ];
        for (case, policies, expected) in rows {
            let counted = session_policy_count(&policies);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} scoping documents, got {counted}"
            );
        }
    }
}
