// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the actions it asks for — the
//! decision taken in FRONT of every operation, before the request's own input is read.
//!
//! Every operation of this service documents the IAM permission it needs ("to use this
//! operation, you must have … permission for …"), and AWS decides such a call at the IAM
//! layer ahead of the service's own code: a caller whose identity-based policies do not
//! allow one of those actions is told it is not authorized rather than told anything about
//! the request it sent, so the refusal comes before the body is validated, before a
//! pagination token is read and before anything of the account is reported. The decision is
//! taken per request, so a statement `iam:PutRolePolicy` wrote refuses the next call and one
//! `iam:DeleteRolePolicy` removed stops granting it.
//!
//! `AccessDeniedException` is the modelled answer — a SERVICE-COMMON error of this model
//! (`smithy_query(query="digest")` lists it under `common_errors`), at
//! [`ACCESS_DENIED_STATUS`] — whose documentation is exactly this failure: "the request is
//! denied because you don't have sufficient access to perform this operation", and which is
//! "also returned, instead of `ResourceNotFoundException`, when you aren't authorized for the
//! resource, so the response doesn't reveal whether the resource exists". Its `reason`
//! carries [`crate::state::refusals::REASON_NOT_AUTHORIZED`] — "your IAM policies don't allow
//! this action".
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same place `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for
//!    the credentials it signed with), else the IAM user that owns the long-term key, else
//!    the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)`, and the SENTENCE a refusal carries, so
//!    this service and every other one handed the same documents answer alike: an explicit
//!    `Deny` wins, otherwise an `Allow` about the request grants it, and with neither the
//!    request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does. They stay
//! in the service crate because hoisting them into `service-common` would make every service
//! that depends on that crate link the IAM and STS service crates.
//!
//! ## The actions and the resource
//!
//! An action is `payments:<OperationName>` ("Actions defined by AWS Payments", IAM Service
//! Authorization Reference), which is this service's `arnNamespace` and the name every
//! request to it is signed under. Four operations document a SECOND required action beside
//! their own ([`NEEDS_PAYMENT_STATUS`]), and a caller missing either is refused naming the
//! one that is missing, in the order the documentation states them.
//!
//! The resource is the account's payments resources ([`account_resources`]) for every
//! operation that addresses none of its own, and the payment instrument the request names for
//! the one whose documentation says the permission "can be scoped to the instrument's ARN"
//! ([`instrument_resource`]). It is built from what the request CARRIED rather than from a
//! stored record, so the decision cannot depend on whether that instrument exists and a
//! refused caller learns nothing about what the account holds.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents, so every action
//! it asks for is refused, and the refusal names that state rather than the key it presented,
//! which this module never quotes back.

use ::std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::OperationContext;

use crate::ops::types::AccessDeniedException;
use crate::state::refusals;

/// This service's IAM action namespace: an action is `payments:<OperationName>`, which is
/// this service's `arnNamespace` / `endpointPrefix` (`smithy_query(query="service_info")`)
/// and also the name every request to it is signed under.
pub const ACTION_PREFIX: &str = "payments";

/// The second action four of this service's operations require: "you must have … permission
/// for both `payments:<Operation>` and `payments:GetPaymentStatus`". It is an action of this
/// service that binds no operation of its own, which is why it is named here rather than
/// resolved from the routing table.
pub const PAYMENT_STATUS_ACTION: &str = "GetPaymentStatus";

/// The operations whose documentation requires [`PAYMENT_STATUS_ACTION`] beside their own
/// action (`smithy_query(query="doc",shape="<Operation>")` for each). The two instrument
/// operations document their own action alone, so they are not here.
const NEEDS_PAYMENT_STATUS: &[&str] = &[
    "GetAccountBalance",
    "ListFinancialRecords",
    "GetFinancialRecord",
    "BatchGetFinancialRecord",
];

/// The status the model binds `AccessDeniedException` to (`@httpError(403)`,
/// `smithy_query(query="shape",shape="AccessDeniedException")`), and its wire name.
pub const ACCESS_DENIED_STATUS: u16 = 403;
pub const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The wildcard IAM writes into a resource field it does not pin.
const ANY: &str = "*";

/// The resource type this service's one addressable resource is published under, as every
/// instrument ARN this service emits spells it.
const PAYMENT_INSTRUMENT_TYPE: &str = "payment-instrument";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The payments resources of this account, which is the resource IAM judges an action that
/// addresses no resource of its own against: every field of the service's ARN form left
/// wildcarded except the account that holds them.
#[must_use]
pub fn account_resources() -> String {
    ::engine::emulator_arn(ACTION_PREFIX, ANY, &format!("{ANY}:{ANY}"))
}

/// The ARN of the payment instrument a request NAMES, from the identifier it carried —
/// either already an ARN or the instrument's id, the two forms the member accepts.
#[must_use]
pub fn instrument_resource(identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    ::engine::emulator_arn(
        ACTION_PREFIX,
        "",
        &format!("{PAYMENT_INSTRUMENT_TYPE}:{identifier}"),
    )
}

/// Every IAM action `operation` requires, in the order its documentation states them.
#[must_use]
pub fn required_actions(operation: &str) -> Vec<String> {
    let mut actions = vec![iam::iam_action(ACTION_PREFIX, operation)];
    if NEEDS_PAYMENT_STATUS.contains(&operation) {
        actions.push(iam::iam_action(ACTION_PREFIX, PAYMENT_STATUS_ACTION));
    }
    actions
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`::smithy_server_runtime::Operation::NAME`]) and `resource` the ARN the request
/// addresses.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the modelled refusal otherwise. Taken BEFORE the input is read and before the
/// store is reached, so a refused call validates nothing and reports nothing about what the
/// account holds. Every action the operation requires has to be allowed, and the refusal names
/// the first one that is not.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due — a write owed at the same instant whether
/// or not anybody called, which is why a REPORTING operation of this service may take this
/// decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Result<(), AccessDeniedException> {
    let caller = caller(engine, ctx);
    for action in required_actions(operation) {
        allows(&caller, &action, resource)?;
    }
    Ok(())
}

/// Whether the caller's own documents allow one action on one resource, in IAM's evaluation
/// order: an explicit `Deny` in a document that CAN be read refuses whatever else the
/// principal carries; otherwise a grant is needed, which a caller this gate does not bound has
/// by definition; and a grant is capped by the permissions boundary, since "a permissions
/// boundary sets the maximum permissions that an identity-based policy can grant" (IAM,
/// permissions boundaries).
fn allows(caller: &Caller, action: &str, resource: &str) -> Result<(), AccessDeniedException> {
    // An identity-based document states no `Principal` element, so the decision rests on the
    // action and the resource the request addressed.
    let request = iam::Request::new(action, resource, &[]);
    let said = iam::identity_decision(&caller.documents, &request);
    if said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    if !(iam::is_allowed(said, Decision::NotStated) || caller.identity_is_unbounded()) {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            &iam::no_identity_policy_allows(action),
        ));
    }
    let Some(boundary) = &caller.boundary else {
        return Ok(());
    };
    let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
        Decision::Allowed => return Ok(()),
        // An explicit deny is a fact about the boundary document, so the refusal names it; a
        // boundary that merely states nothing withheld the grant the policies gave.
        Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
        Decision::NotStated => iam::no_permissions_boundary_allows(action),
    };
    Err(not_authorized(&caller.arn, action, resource, &reason))
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it — the one sentence every authorizing
/// service in this tree words it as ([`iam::not_authorized_by_identity_policy`]). Every value
/// in it comes from the request and from the stored policies.
#[must_use]
pub fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: iam::not_authorized_by_identity_policy(principal, action, resource, reason),
        reason: Some(refusals::REASON_NOT_AUTHORIZED.to_string()),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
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
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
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
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document, so every action
    // it asks for is refused — and the refusal names the credential's STATE rather than the
    // key id that was presented, which this module never quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(_) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (the map `iam:GetUser` resolves a caller through), so a request signed
    // with one speaks for THAT user and is judged on the user's policies. A key the IAM store
    // does not hold either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
        }
    }
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the actions a request is judged against are this service's own, and the four
    /// operations whose documentation requires `payments:GetPaymentStatus` beside their own
    /// action are judged against both, in that order.
    #[test]
    fn each_operation_is_judged_against_the_actions_its_documentation_requires() {
        // (the operation, the actions its documentation requires)
        let rows: &[(&str, &[&str])] = &[
            (
                "GetAccountBalance",
                &["payments:GetAccountBalance", "payments:GetPaymentStatus"],
            ),
            (
                "ListFinancialRecords",
                &["payments:ListFinancialRecords", "payments:GetPaymentStatus"],
            ),
            (
                "GetFinancialRecord",
                &["payments:GetFinancialRecord", "payments:GetPaymentStatus"],
            ),
            (
                "BatchGetFinancialRecord",
                &[
                    "payments:BatchGetFinancialRecord",
                    "payments:GetPaymentStatus",
                ],
            ),
            ("GetPaymentInstrument", &["payments:GetPaymentInstrument"]),
            ("ListPaymentInstruments", &["payments:ListPaymentInstruments"]),
        ];
        for (operation, expected) in rows {
            let asked = required_actions(operation);
            assert_eq!(
                asked, *expected,
                "case {operation:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }

    /// RULE: the resource an action is judged against is built from the request, never from a
    /// stored record — the account's payments resources for an operation that addresses none,
    /// and the instrument's own ARN for the one whose permission can be scoped to it, in
    /// either form its identifier accepts.
    #[test]
    fn the_judged_resource_is_built_from_the_request() {
        let account = ::engine::emulator_account_id();
        let account_wide = account_resources();
        assert_eq!(
            account_wide,
            format!("arn:aws:payments:*:{account}:*:*"),
            "case \"an operation addressing no resource\": expected the account's payments \
             resources, got {account_wide:?}"
        );
        let arn = format!("arn:aws:payments::{account}:payment-instrument:cc-1234");
        // (case, the identifier the request carried, the ARN it addresses)
        let rows: &[(&str, &str, String)] = &[
            ("an id", "cc-1234", arn.clone()),
            ("an ARN", arn.as_str(), arn.clone()),
            (
                "an id this account does not hold",
                "no-such-instrument",
                format!("arn:aws:payments::{account}:payment-instrument:no-such-instrument"),
            ),
        ];
        for (case, identifier, expected) in rows {
            let addressed = instrument_resource(identifier);
            assert_eq!(
                addressed, *expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused it, and it carries the modelled reason for a caller
    /// whose policies do not allow the action.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = "arn:aws:sts::000000000000:assumed-role/balance-reader/session-1";
        let resource = account_resources();
        for action in ["payments:GetAccountBalance", "payments:GetPaymentStatus"] {
            let reason = iam::no_identity_policy_allows(action);
            let refusal = not_authorized(principal, action, &resource, &reason);
            assert_eq!(
                refusal.message,
                format!(
                    "User: {principal} is not authorized to perform: {action} on resource: \
                     {resource} because no identity-based policy allows the {action} action"
                ),
                "case {action:?}: expected IAM's wording, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason.as_deref(),
                Some(refusals::REASON_NOT_AUTHORIZED),
                "case {action:?}: expected the modelled reason, got {:?}",
                refusal.reason
            );
        }
    }
}
