// SPDX-License-Identifier: CC0-1.0

//! What IAM lets the CALLER of this service do: the principal a request speaks for, the
//! identity-based policies in force on it, and the decision an operation takes before it
//! acts.
//!
//! ## The rule
//!
//! An operation that needs a permission asks here with the ACTION that permission is
//! published as and the RESOURCE the request addresses, and is answered with the sentence
//! IAM refuses the call with, or `None` when nothing refuses it. Which action and which
//! resource those are is the asking operation's own statement — the owning service's
//! action on the protected resource for the association mutations
//! ([`super::association_authorization`]), WAF's own web ACL read for the report of the web
//! ACL in front of a resource — and the decision is taken BEFORE anything is resolved or
//! written, so a refused call changes nothing and tells its caller nothing about what the
//! account holds.
//!
//! ## The three pieces
//!
//! 1. **who** — the principal the request's access key id speaks for: the role SESSION the
//!    credential was minted for, read from the IAM store's own record of it (written by the
//!    operation that mints a temporary credential, which is the one place a serving service
//!    can read which principal such a credential speaks for), else the IAM user that owns
//!    the long-term key, read from IAM's own `access_keys` registry, else the account's own
//!    published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    own accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule lives — so a document `iam:PutRolePolicy` wrote takes effect on the
//!    next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default
//!    deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the wording of the refusal
//! does. Hoisting the lookups into `service-common` would make every service that depends
//! on that crate link the IAM service crate, which is why each authorizing service keeps
//! its own.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id the IAM
//!   store holds no record for resolves to the account's own identity, which is not a
//!   principal that store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed, which is also what lets one emulated service act on
//!   a caller's behalf.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no principal and no policy can exist.
//!
//! LOCK ORDER: the IAM store's lock is taken and released BEFORE this service's own store
//! lock, every caller authorizing first and reaching the store after. IAM does not read
//! this service's state.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The refusal this request is answered with when IAM does not allow the caller to perform
/// `action` on `resource`, and `None` when nothing refuses it.
///
/// `None` covers two cases, neither of which refuses anything: a caller this gate does not
/// bound (see the module docs), and a caller whose policies allow the action.
///
/// Asked with NO store guard of this service held, and BEFORE the resource the request
/// names is resolved: the decision is about the request's action and resource, so it does
/// not depend on whether that resource exists — which is what keeps a refused call from
/// telling an unauthorized caller whether it does.
#[must_use]
pub fn denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
) -> Option<String> {
    let caller = caller(engine, ctx);
    // Nothing this gate can read bears on the request: no document that could deny it, no
    // boundary that could cap it, and a credential it does not bound.
    if caller.documents.is_empty() && caller.boundary.is_none() && caller.unbounded() {
        return None;
    }
    let refusal = withheld(&caller, action, resource)?;
    ::tracing::info!(
        action,
        "iam does not allow this caller to perform the action on the resource it named"
    );
    Some(refusal)
}

/// The sentence IAM refuses `caller` performing `action` on `resource` with, or `None` when
/// the documents in force on that principal permit it.
///
/// IAM's own evaluation ORDER: an explicit `Deny` in a document that CAN be read refuses the
/// request whatever else the principal carries; then a GRANT is needed, which is an
/// identity-based allow or a caller this gate does not bound ([`Caller::unbounded`]); then
/// the permissions boundary caps it — "a permissions boundary sets the maximum permissions
/// that an identity-based policy can grant" (IAM, permissions boundaries) — taking
/// permissions away and granting none of its own.
fn withheld(caller: &Caller, action: &str, resource: &str) -> Option<String> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and the services these decisions are taken for publish no resource-based
    // policy over the resources they address, so the decision rests on the action and the
    // resource.
    let request = iam::Request::new(action, resource, &caller.principals);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the request
    // whatever else the principal carries — including a grant this emulator cannot read,
    // which only lifts the DEFAULT deny of a request no readable statement allows.
    if identity_said == Decision::Denied {
        return Some(refusal(
            caller,
            action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    if !(iam::is_allowed(identity_said, Decision::NotStated) || caller.unbounded()) {
        return Some(refusal(
            caller,
            action,
            resource,
            &iam::no_identity_policy_allows(action),
        ));
    }
    // The account's own credential carries no boundary.
    let boundary = caller.boundary.as_ref()?;
    let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
        Decision::Allowed => return None,
        // An explicit deny is a fact about the boundary document, so the refusal names it; a
        // boundary that merely states nothing withheld the grant the identity-based policies
        // gave.
        Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
        Decision::NotStated => iam::no_permissions_boundary_allows(action),
    };
    Some(refusal(caller, action, resource, &reason))
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it.
///
/// The tree's one wording of an identity-based authorization failure
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), called
/// rather than written again. Every value in it comes from the request and from the stored
/// policies — the principal from the credential the request presented, the action from what
/// the operation asked about, the resource from the ARN the request carried.
fn refusal(caller: &Caller, action: &str, resource: &str, reason: &str) -> String {
    iam::not_authorized_by_identity_policy(&caller.arn, action, resource, reason)
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session's own ARN, and the ARN of the IAM role
    /// behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let ambient = ::service_common::caller_principal::ambient_user_arn();
    let mut caller = Caller {
        account_credential: true,
        principals: vec![ambient.clone()],
        arn: ambient,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    // No IAM store on this engine: no principal and no policy can exist, so nothing can be
    // judged and the caller is left unbounded (see the module docs) — whatever credential it
    // presented.
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A TEMPORARY credential of a role session: "the temporary security credentials … have
    // the permissions of the role" (`AssumeRole`), so the principal is the session and the
    // documents are the ROLE's, under the ARN the account holds the role by — which carries
    // its PATH, where the session ARN does not.
    if let Some(session) = store.role_session(&access_key_id, iam_store::now()) {
        let session_arn = session.session_arn.clone();
        let role_arn = session.role_arn.clone();
        caller.account_credential = false;
        caller.arn = session_arn.clone();
        caller.principals = vec![session_arn, role_arn.clone()];
        caller.read_policies_of(&store, &role_arn);
        return caller;
    }
    // IAM's store maps an access key id to the user that owns it (`access_keys`, the map
    // IAM's own `GetUser` resolves a caller through), so a request signed with one speaks for
    // THAT user and is judged on the user's policies. A key that store does not hold is the
    // account's own published credential.
    if let Some(user) = store
        .access_keys
        .get(&access_key_id)
        .and_then(|record| store.users.get(&record.user_key))
    {
        let user_arn = user.arn.clone();
        caller.account_credential = false;
        caller.arn = user_arn.clone();
        caller.principals = vec![user_arn.clone()];
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller carrying `documents` as its identity-based policies, spelled as an
    /// assumed-role session the way a temporary credential's principal is.
    fn session_caller(documents: &[&str]) -> Caller {
        let arn = format!(
            "arn:aws:sts::{}:assumed-role/waf-operator/probe",
            ::engine::emulator_account_id()
        );
        Caller {
            principals: vec![arn.clone()],
            arn,
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// RULE: the decision is about the ACTION the asking operation named and the RESOURCE
    /// the request addressed — so a policy granting another action of the same service, or
    /// the same action on another resource, authorizes nothing, and an explicit deny refuses
    /// whatever else is granted.
    ///
    /// The rows span both of the actions this service's operations ask about: the owning
    /// service's action on a protected resource (an API Gateway REST API stage, a Cognito
    /// user pool) and WAF's own web ACL read on a web ACL.
    #[test]
    fn the_action_and_the_resource_the_request_named_are_what_authorize() {
        let stage = "arn:aws:apigateway:us-west-2::/restapis/a1b2c3d4e5/stages/prod";
        let pool = "arn:aws:cognito-idp:us-west-2:123456789012:userpool/us-west-2_aBcDeFgHi";
        let web_acl =
            "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/front-door/\
             1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d";
        // (case, the action asked about, the resource addressed, the caller's one policy
        // document, whether the call is authorized)
        let rows: &[(&str, &str, &str, String, bool)] = &[
            (
                "only WAF's own actions, for a stage's own action",
                crate::state::API_GATEWAY_SET_WEB_ACL_ACTION,
                stage,
                r#"{"Statement":[{"Effect":"Allow","Action":["wafv2:GetWebACL","wafv2:DisassociateWebACL"],"Resource":"*"}]}"#.to_string(),
                false,
            ),
            (
                "the owning service's action on this stage",
                crate::state::API_GATEWAY_SET_WEB_ACL_ACTION,
                stage,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{}","Resource":"{stage}"}}]}}"#,
                    crate::state::API_GATEWAY_SET_WEB_ACL_ACTION
                ),
                true,
            ),
            (
                "the owning service's action on another stage",
                crate::state::API_GATEWAY_SET_WEB_ACL_ACTION,
                stage,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{}","Resource":"arn:aws:apigateway:us-west-2::/restapis/z9y8x7w6v5/stages/prod"}}]}}"#,
                    crate::state::API_GATEWAY_SET_WEB_ACL_ACTION
                ),
                false,
            ),
            (
                "the owning service's actions account-wide",
                crate::state::API_GATEWAY_SET_WEB_ACL_ACTION,
                stage,
                r#"{"Statement":[{"Effect":"Allow","Action":"apigateway:*","Resource":"*"}]}"#
                    .to_string(),
                true,
            ),
            (
                "an explicit deny beside a wildcard allow",
                crate::state::API_GATEWAY_SET_WEB_ACL_ACTION,
                stage,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"*","Resource":"*"}},
                    {{"Effect":"Deny","Action":"{}","Resource":"{stage}"}}]}}"#,
                    crate::state::API_GATEWAY_SET_WEB_ACL_ACTION
                ),
                false,
            ),
            (
                "the pool's own association action, for a user pool",
                crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION,
                pool,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{}","Resource":"{pool}"}}]}}"#,
                    crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION
                ),
                true,
            ),
            (
                "the pool's REMOVAL action, for the call that puts one in front",
                crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION,
                pool,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{}","Resource":"{pool}"}}]}}"#,
                    crate::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION
                ),
                false,
            ),
            (
                "WAF's web ACL read on that web ACL",
                crate::state::GET_WEB_ACL_ACTION,
                web_acl,
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{}","Resource":"{web_acl}"}}]}}"#,
                    crate::state::GET_WEB_ACL_ACTION
                ),
                true,
            ),
            (
                "every WAF action EXCEPT the web ACL read",
                crate::state::GET_WEB_ACL_ACTION,
                web_acl,
                r#"{"Statement":[{"Effect":"Allow","Action":["wafv2:GetWebACLForResource","wafv2:AssociateWebACL","wafv2:ListWebACLs"],"Resource":"*"}]}"#
                    .to_string(),
                false,
            ),
        ];
        for (case, action, resource, document, authorized) in rows {
            let caller = session_caller(&[document.as_str()]);
            let withheld = withheld(&caller, action, resource);
            assert_eq!(
                withheld.is_none(),
                *authorized,
                "case {case:?}: expected authorized == {authorized}, got {withheld:?}"
            );
        }
    }

    /// RULE: the refusal is IAM's own sentence — the principal that signed, the action that
    /// was asked about, the resource the request addressed, and which of IAM's rules refused
    /// it.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let stage = "arn:aws:apigateway:eu-west-1::/restapis/f6g7h8i9j0/stages/beta";
        let action = crate::state::API_GATEWAY_SET_WEB_ACL_ACTION;
        let caller = session_caller(&[
            r#"{"Statement":[{"Effect":"Allow","Action":"wafv2:*","Resource":"*"}]}"#,
        ]);
        let stated = withheld(&caller, action, stage)
            .unwrap_or_else(|| panic!("case \"no grant\": the call must be refused"));
        assert_eq!(
            stated,
            format!(
                "User: {} is not authorized to perform: {action} on resource: {stage} because no \
                 identity-based policy allows the {action} action",
                caller.arn
            ),
            "case \"no grant\": expected IAM's wording, got {stated:?}"
        );
    }
}
