// SPDX-License-Identifier: CC0-1.0

//! The identity-based documents in force on ONE IAM role, and IAM's own order of reading them.
//!
//! Every question this service asks about what a ROLE may do — the calls a mounted Amazon EFS
//! volume is authorized by ([`super::efs_volume_authorization`]), the registration the container
//! agent on an instance makes as the role that instance runs as
//! ([`super::instance_registration_authorization`]) — is the same question, so it is read one
//! way: the documents the role carries, the permissions boundary that CAPS them, and whether the
//! role carries an attachment whose document this account does not hold.
//!
//! Nothing is withheld on evidence this emulator does not have, which is the reading every one of
//! those questions takes ([`super::role_withholds_assumption`]): a role ARN this account's IAM
//! holds no role under, and a role carrying a grant this emulator cannot read, say nothing about
//! what that role may do.
//!
//! The documents are read through the IAM service's OWN accessors, where the collection rule
//! itself lives, so a document `iam:PutRolePolicy` wrote takes effect on the next question and
//! deleting it lifts it again.
//!
//! LOCK ORDER: read under the IAM store's own lock with no guard of this service's store held,
//! and only owned values leave it — the contract every cross-store read of this crate has.

use ::service_common::iam_authorization::{self as iam, Decision};

use crate::state::IamState;

/// The identity-based documents in force on ONE role, read ONCE: a caller asking about several
/// actions walks these rather than reading the store's documents again per action.
pub(super) struct RolePolicies {
    /// The documents the role carries: its inline policies and the default version of each
    /// managed policy attached to it.
    documents: Vec<iam::PreparedDocument>,
    /// The permissions boundary that CAPS them, for a role carrying one this emulator holds
    /// the document of.
    boundary: Option<Vec<iam::PreparedDocument>>,
    /// Whether the role carries an attachment whose document this account does not hold.
    uncarried: bool,
}

impl RolePolicies {
    /// What `iam` holds in force on `role_arn`, and `None` when nothing of the kind can be
    /// shown: this account's IAM holds no role under that ARN (it may belong to another
    /// account), or the store holds no policies to read for it.
    pub(super) fn read(iam: &IamState, role_arn: &str) -> Option<Self> {
        // The role itself first: a value this account's IAM holds no role under says nothing
        // about what that role may do.
        iam.roles.values().find(|role| role.arn == role_arn)?;
        let policies = iam.principal_policies(role_arn)?;
        // "A permissions boundary sets the maximum permissions that an identity-based policy
        // can grant to an entity": the boundary CAPS what those policies grant and grants
        // nothing itself. A role carrying none is capped by nothing.
        let boundary = iam
            .permissions_boundary_document(role_arn)
            .map(|document| iam::prepare_documents(::std::slice::from_ref(&document)));
        Some(Self {
            documents: iam::prepare_documents(&policies.documents),
            boundary,
            uncarried: !policies.uncarried.is_empty(),
        })
    }

    /// Whether the documents in force WITHHOLD `action` on `resource` in the condition context
    /// `context` states, read in IAM's own order: an explicit `Deny` wins, a request no
    /// readable statement allows falls to the default deny, and a grant the permissions
    /// boundary does not also allow is not a permission the role has.
    ///
    /// An attachment whose document this account does not hold is a grant this emulator cannot
    /// read, so it cannot be the basis of a refusal — but it cannot overturn one either.
    pub(super) fn withholds(
        &self,
        action: &str,
        resource: &str,
        context: &[(String, String)],
    ) -> bool {
        let request = iam::Request::new(action, resource, &[]).with_context(context);
        let stated = iam::identity_decision_prepared(&self.documents, &request);
        let granted =
            stated == Decision::Allowed || (stated != Decision::Denied && self.uncarried);
        // A call an identity-based policy explicitly DENIES is already withheld on that deny,
        // so no ceiling is read for it.
        let capped = if stated == Decision::Denied {
            Decision::Allowed
        } else {
            self.boundary.as_ref().map_or(Decision::Allowed, |boundary| {
                iam::identity_decision_prepared(boundary, &request)
            })
        };
        !granted || capped != Decision::Allowed
    }
}
