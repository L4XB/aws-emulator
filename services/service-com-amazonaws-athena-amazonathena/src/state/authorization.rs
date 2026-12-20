// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for, decided
//! BEFORE the operation reads or writes anything.
//!
//! Athena publishes its workgroups as an IAM RESOURCE, and the operations that act on one
//! document the requirement in their own words — "Requires you to have access to the
//! workgroup in which the query ran" (`StartQueryExecution`), "Requires that you have
//! access to the workgroup" (`CreateNamedQuery`). So a caller whose identity-based policies
//! grant an Athena action only on one workgroup's ARN may perform it there and nowhere
//! else: the identical request naming another workgroup is refused, and the refusal is a
//! property of the (principal, action, resource) triple rather than of anything the
//! workgroup holds.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same record
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one the
//!    caller reads back for the credentials it signed with), else the IAM user that owns the
//!    long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutUserPolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! How the refusal is WORDED is Athena's own ([`not_authorized`]): it names the action the
//! caller asked for and nothing else — not the principal, not the resource, and not which of
//! IAM's rules refused — and closes with the sentence that tells the caller what to do about
//! it. So the decision is shared and the wording is not.
//!
//! The same three pieces answer one more question, for a different service's actions: what
//! the caller may do in the AWS Glue Data Catalog a query addresses, which Athena reaches on
//! the caller's behalf ([`first_refusal`], worded by [`super::catalog_authorization`]).
//!
//! Only the store LOOKUPS and this service's own wording live here; the decision does not.
//! That is the split every other gate in this tree makes, and the lookups stay in this crate
//! for the reason those keep theirs there: hoisting them into `service-common` would make
//! every service that depends on that crate link the IAM and STS service crates. WHICH IAM
//! entity a principal ARN names carries no such dependency, so it is read through the shared
//! [`::service_common::iam_role`] rather than parsed again here.
//!
//! ## The action and the resource
//!
//! The action is `athena:<OperationName>` — this service's `arnNamespace`, which is also its
//! `sigv4Name` (`smithy_query(query="service_info")`) — so one statement scoped to this
//! service's actions covers every operation of it and nothing outside it.
//!
//! The resource is the one the call ACTS ON, in the Region the call was signed for: the
//! workgroup the REQUEST names ([`work_group_arn`]), spelled as the request spelled it, for
//! the operations that act on a workgroup, and the system table ([`system_table_arn`]) for
//! the operations that act on Athena's system tables — the account's configuration for the
//! calls that name one, and every table of the catalog for the call that reports their
//! statuses ([`authorize_each`]). Taking it from the request rather than from a stored record
//! is what keeps the decision independent of whether that resource exists — which is also what
//! keeps a refused call from telling an unauthorized caller whether it does. An operation
//! whose workgroup member is optional addresses the account's default workgroup
//! ([`crate::state::DEFAULT_WORK_GROUP`]) when the request names none, because that is the
//! workgroup the call would act in.
//!
//! Athena publishes no resource-based policy of its own — the model declares no policy
//! operation and no policy member — so the decision here is the identity-based one alone.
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
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::scaffolded::AccessDenied;

/// This service's IAM action prefix, and the namespace every Athena ARN carries: its
/// `arnNamespace`, which is also its `sigv4Name` (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "athena";

// The resource types an Athena workgroup and an Athena system table are addressed by in an
// ARN, stated once beside the other Athena resource types a caller-supplied ARN can name
// (see `super::resource_tags`), so the spelling a decision is taken on and the spelling a tag
// write is resolved by cannot drift apart.
use super::resource_tags::{SYSTEM_TABLE_RESOURCE_TYPE, WORK_GROUP_RESOURCE_TYPE};

/// The Region an ARN this gate builds carries when the request carries no SigV4 credential
/// scope to read one from: the Region an AWS SDK falls back to when none is configured.
const DEFAULT_REGION: &str = "us-east-1";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The Region the ARN a request is judged against carries: the Region of the caller's SigV4
/// credential scope, or [`DEFAULT_REGION`] when the request carries none.
///
/// The scope is parsed by `emulator_server::sigv4_credential_scope`, the single source of
/// SigV4-scope parsing, so a header that is not a well-formed SigV4 `Authorization` yields
/// the default rather than a bogus Region.
#[must_use]
pub fn region_from_request(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of the workgroup `work_group` names, in the Region the call was signed for.
///
/// Built through [`::engine::emulator_arn`], so the account segment is the one canonical
/// account id every generated emulator presents.
#[must_use]
pub fn work_group_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    work_group: &str,
) -> String {
    resource_arn(ctx, WORK_GROUP_RESOURCE_TYPE, work_group)
}

/// The ARN of the system table `table` names, in the Region the call was signed for.
///
/// `table` is the name the resource is addressed by: the configuration a request names under
/// its `TableName` member (`SystemTableName`, whose one value is
/// [`super::SYSTEM_TABLE_NAME_ALL`]) for the operations that act on the account's
/// configuration, and the table's own name (`SystemTableType`, the catalog
/// [`super::SYSTEM_TABLES`] holds) for a call that acts on the tables themselves. Those are
/// DIFFERENT resources, so a grant scoped to one of them does not cover the other.
#[must_use]
pub fn system_table_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    table: &str,
) -> String {
    resource_arn(ctx, SYSTEM_TABLE_RESOURCE_TYPE, table)
}

/// The ARN of this service's resource of type `resource_type` named `name`, in the Region the
/// call was signed for.
///
/// The ONE place an Athena resource ARN a decision is taken on is spelled: the resource field
/// is `<type>/<name>`, as this service's resource-type table publishes it, and the ARN is
/// built through [`::engine::emulator_arn`], so the account segment is the one canonical
/// account id every generated emulator presents.
fn resource_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource_type: &str,
    name: &str,
) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        &region_from_request(ctx.parts()),
        &format!("{resource_type}/{name}"),
    )
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `resource` the ARN the request NAMES
/// ([`work_group_arn`]).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the refusal otherwise, which each operation answers as its own
/// `AccessDeniedException`. Call it BEFORE the store is read or written, and with the ARN
/// built from what the request carried rather than from a stored record.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises
/// the session expiries the clock has already made due; that write is owed at the same
/// instant whether or not anybody called, which is why a REPORTING operation of this service
/// takes this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Result<(), AccessDenied> {
    let resource = resource.to_string();
    authorize_each(engine, ctx, operation, ::std::slice::from_ref(&resource))
}

/// The same decision for an operation that acts on SEVERAL resources at once: `Ok(())` only
/// where IAM permits the action on EVERY one of `resources`, and the refusal as soon as one
/// of them is not covered.
///
/// An operation whose request names no resource member still addresses the resources it acts
/// on — `ListSystemTableStatuses` reports the status of every system table of the catalog —
/// so a caller whose policies cover none of them, or only some, is refused rather than served
/// a narrowed answer: the listing is one answer about all of them. The caller is resolved once
/// for the whole list, and the refusal is the same wording a single-resource decision states
/// ([`not_authorized`]), naming the action alone.
pub fn authorize_each<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resources: &[String],
) -> Result<(), AccessDenied> {
    let action = format!("{ACTION_PREFIX}:{operation}");
    let caller = caller(engine, ctx);
    match resources
        .iter()
        .find_map(|resource| refused(&caller, &action, resource))
    {
        None => Ok(()),
        Some(_) => Err(not_authorized(&action)),
    }
}

/// Why IAM refuses the caller of this request one of the actions `asked`, or `None` when it
/// permits every one of them.
///
/// `asked` are `(action, resource)` pairs IN THE ORDER the service performs them, each
/// action spelled in full (`<prefix>:<ActionName>`): the FIRST one refused is what a caller
/// is told about, because that is where the work stopped. The caller is resolved once for
/// the whole list.
///
/// The SAME decision [`authorize`] takes, for the actions of ANOTHER service this service
/// performs on the caller's behalf: Athena reaches the AWS Glue Data Catalog with the
/// caller's own identity, so what a query may read there is decided out of the caller's
/// identity-based policies rather than out of this service's permissions (see
/// [`super::catalog_authorization`], which words that refusal).
pub fn first_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    asked: &[(String, String)],
) -> Option<Refusal> {
    let caller = caller(engine, ctx);
    asked.iter().find_map(|(action, resource)| {
        refused(&caller, action, resource).map(|how| Refusal {
            principal: caller.arn.clone(),
            action: action.clone(),
            resource: resource.clone(),
            how,
        })
    })
}

/// One action on one resource that IAM refused, and whom to.
#[derive(Debug, Clone)]
pub struct Refusal {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    pub principal: String,
    /// The action that was refused, spelled in full.
    pub action: String,
    /// The ARN of the resource it was asked about.
    pub resource: String,
    /// What refused it.
    pub how: RefusedBy,
}

/// What refused an action: IAM's two ways of reaching a deny.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedBy {
    /// No readable statement allows the action, so it falls to IAM's default deny.
    NoAllow,
    /// A readable statement DENIES it explicitly, which no allow can lift.
    ExplicitDeny,
}

/// Whether the documents in force on `caller` refuse `action` on `resource`, and how.
///
/// The one decision this gate takes, wherever it is taken from: an explicit `Deny` wins,
/// otherwise an `Allow` about the request grants it, with neither the request falls to
/// IAM's default deny, and a permissions boundary caps whatever was granted.
fn refused(caller: &Caller, action: &str, resource: &str) -> Option<RefusedBy> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and Athena publishes no resource-based policy (see the module docs), so
    // the decision below rests on the action and the resource.
    let request = iam::Request::new(action, resource, &caller.principals);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Some(RefusedBy::ExplicitDeny);
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Some(RefusedBy::NoAllow);
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not
    // a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        if iam::identity_decision(::std::slice::from_ref(boundary), &request) != Decision::Allowed {
            return Some(RefusedBy::NoAllow);
        }
    }
    None
}

/// The principal a request speaks for, as `sts:GetCallerIdentity` reports it — which is what
/// a refusal this service words names the caller by.
///
/// Resolved the same way every decision here resolves it ([`caller`]), so one request is one
/// principal whichever refusal names it.
pub fn caller_principal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    caller(engine, ctx).arn
}

/// Whether the policies in force refuse the caller a call this service makes to ANOTHER
/// service's resource FOR it — the object write a query's results are saved by
/// ([`super::result_access`]) — or `false` when they permit it.
///
/// Such a call is made with the CALLER's permissions rather than with this service's own, so
/// it is decided by exactly the two documents the other service would decide it by: the
/// identity-based documents in force on the caller, and the resource-based `policy` the
/// addressed resource carries (`None` for one carrying none). The rule is the module docs'
/// rule over those two halves: an explicit `Deny` in either refuses the call whatever any
/// grant says, and otherwise it needs an `Allow` — in the caller's own documents, or in the
/// resource's policy naming the caller.
///
/// `call` is what the other service's gate would decide: its own action and ARN, plus the
/// condition keys that call carries and the ones it answers — the request headers Athena's own
/// call would send — so a statement written over one of them is decided by the value the call
/// really carries rather than left to the reading of a key nothing answered.
/// What one call this service makes to ANOTHER service's resource FOR its caller asks for:
/// everything a statement about that call is decided against.
#[derive(Debug, Clone, Copy)]
pub struct PerformedCall<'a> {
    /// The IAM action of the other service (`s3:PutObject`).
    pub action: &'a str,
    /// That service's own ARN for what the call addresses.
    pub resource: &'a str,
    /// The condition keys the call CARRIES, as `(key, value)` pairs — the request members the
    /// other service publishes keys for.
    pub conditions: &'a [(String, String)],
    /// The condition keys this call ANSWERS, whether or not it carries a value for each: the
    /// keys whose absence from [`Self::conditions`] means the call states none, rather than
    /// that this emulator cannot say. A clause over any other key leaves its statement
    /// undecided.
    pub published: &'a [&'a str],
}

pub fn performed_for_caller_refused<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    policy: Option<&str>,
    call: &PerformedCall<'_>,
) -> bool {
    let PerformedCall {
        action,
        resource,
        conditions,
        published,
    } = *call;
    let caller = caller(engine, ctx);
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(conditions)
        .with_published_keys(published);
    if let Some(policy) = policy {
        // A resource statement that DENIES refuses each of the account's principals, so the
        // deny is decided against the account's own spellings beside the principal's
        // ([`iam::account_principals`]); a GRANT is read against the principal's alone.
        let denied: Vec<String> = caller
            .principals
            .iter()
            .cloned()
            .chain(
                caller
                    .principals
                    .iter()
                    .flat_map(|principal| iam::account_principals(principal)),
            )
            .collect();
        let denying = iam::Request::new(action, resource, &denied)
            .with_context(conditions)
            .with_published_keys(published);
        if iam::resource_decision(policy, &denying) == Decision::Denied {
            return true;
        }
    }
    let identity_said = iam::identity_decision(&caller.documents, &request);
    if identity_said == Decision::Denied {
        return true;
    }
    let resource_said = policy.map_or(Decision::NotStated, |policy| {
        iam::resource_decision(policy, &request)
    });
    let granted = iam::is_allowed(identity_said, resource_said)
        // The account's own credential, and a principal carrying a grant this emulator
        // cannot read, are not bounded by the identity-based half (see the module docs).
        || (resource_said != Decision::Denied && caller.identity_is_unbounded());
    if !granted {
        return true;
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant": the same cap this gate's own decision applies.
    if let Some(boundary) = &caller.boundary {
        if iam::identity_decision(::std::slice::from_ref(boundary), &request) != Decision::Allowed {
            return true;
        }
    }
    false
}

/// The refusal Athena states an authorization failure with: the action the caller asked for,
/// and what to do about it.
///
/// FIXED text either side of the action, which is the only part that comes from the request.
/// Athena names NOTHING else in it — not the calling principal, not the resource the request
/// addressed, and not which of IAM's rules refused — so a refusal discloses neither what the
/// caller's policies say nor whether the resource it named exists.
fn not_authorized(action: &str) -> AccessDenied {
    AccessDenied::new(format!(
        "You are not authorized to perform: {action} on the resource. After your AWS \
         administrator or you have updated your permissions, please try again."
    ))
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — which IAM entity's
    /// policies are the ones in force is read off it.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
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
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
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
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The
        // key id it presented is NOT quoted back — this module echoes no value of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
        Err(_) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the
    // user's policies rather than served as the account. A key the IAM store does not hold
    // either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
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

    /// The decision one stored document reaches about an action on a resource, through the
    /// shared evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[]),
        )
    }

    /// RULE: the action this gate asks about is `athena:<OperationName>`, so a policy scoped
    /// to this service's actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"athena:*","Resource":"*"}]}"#;
        for operation in [
            "StartQueryExecution",
            "ListQueryExecutions",
            "CreateWorkGroup",
            "GetWorkGroup",
            "UpdateWorkGroup",
            "CreatePreparedStatement",
            "ImportNotebook",
        ] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reached = decision(document, &action, "*");
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected athena:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "glue:GetTable", "*");
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected athena:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: a workgroup's resource portion is `workgroup/<WorkGroupName>`, so the resource a
    /// decision is taken on is the workgroup the request named.
    #[test]
    fn a_work_groups_resource_portion_names_the_requested_work_group() {
        for work_group in ["primary", "analytics-team", "wg.one_2-3"] {
            let arn = ::engine::emulator_arn(
                ACTION_PREFIX,
                DEFAULT_REGION,
                &format!("{WORK_GROUP_RESOURCE_TYPE}/{work_group}"),
            );
            assert_eq!(
                arn,
                format!(
                    "arn:aws:athena:{DEFAULT_REGION}:{}:workgroup/{work_group}",
                    ::engine::emulator_account_id()
                ),
                "case {work_group:?}: expected this workgroup's ARN, got {arn:?}"
            );
        }
    }

    /// RULE: a system table's resource portion is `system-table/<name>`, and the name is the
    /// one the call acts on — so a grant scoped to the account's CONFIGURATION
    /// (`system-table/ALL`, the one value of `SystemTableName`) does not cover a decision taken
    /// on one of the TABLES (`system-table/<SystemTableType>`, the catalog
    /// `crate::state::SYSTEM_TABLES` holds), while one scoped to every system table covers
    /// both.
    #[test]
    fn a_system_tables_resource_portion_names_the_table_acted_on() {
        let names: Vec<&str> = ::std::iter::once(crate::state::SYSTEM_TABLE_NAME_ALL)
            .chain(crate::state::SYSTEM_TABLES.iter().copied())
            .collect();
        for name in names {
            let arn = ::engine::emulator_arn(
                ACTION_PREFIX,
                DEFAULT_REGION,
                &format!("{SYSTEM_TABLE_RESOURCE_TYPE}/{name}"),
            );
            assert_eq!(
                arn,
                format!(
                    "arn:aws:athena:{DEFAULT_REGION}:{}:system-table/{name}",
                    ::engine::emulator_account_id()
                ),
                "case {name:?}: expected this system table's ARN, got {arn:?}"
            );
        }

        let action = format!("{ACTION_PREFIX}:ListSystemTableStatuses");
        let every = ::engine::emulator_arn(
            ACTION_PREFIX,
            DEFAULT_REGION,
            &format!("{SYSTEM_TABLE_RESOURCE_TYPE}/*"),
        );
        let configuration = ::engine::emulator_arn(
            ACTION_PREFIX,
            DEFAULT_REGION,
            &format!(
                "{SYSTEM_TABLE_RESOURCE_TYPE}/{}",
                crate::state::SYSTEM_TABLE_NAME_ALL
            ),
        );
        // (case, the resource the allow is scoped to, whether it covers a table of the catalog)
        let rows: &[(&str, &str, bool)] = &[
            ("every system table", every.as_str(), true),
            ("the account's configuration alone", configuration.as_str(), false),
        ];
        for (case, scoped_to, covers) in rows {
            let document = format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{scoped_to}"}}]}}"#
            );
            for table in crate::state::SYSTEM_TABLES {
                let arn = ::engine::emulator_arn(
                    ACTION_PREFIX,
                    DEFAULT_REGION,
                    &format!("{SYSTEM_TABLE_RESOURCE_TYPE}/{table}"),
                );
                let reached = decision(&document, &action, &arn);
                let allowed = reached == Decision::Allowed;
                assert_eq!(
                    allowed, *covers,
                    "case {case:?} on {table:?}: an allow scoped to {scoped_to} must {}cover \
                     the listing, got {reached:?}",
                    if *covers { "" } else { "not " }
                );
            }
        }
    }

    /// RULE: the refusal names the action the caller asked for, between Athena's own fixed
    /// text, and nothing else of the request or of the policies that refused it.
    #[test]
    fn the_refusal_names_the_action_and_nothing_else() {
        let principal = "arn:aws:iam::000000000000:user/analyst";
        let work_group = "analytics-team";
        for operation in ["StartQueryExecution", "GetWorkGroup"] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let refusal = not_authorized(&action);
            let stated = format!(
                "You are not authorized to perform: {action} on the resource. After your AWS \
                 administrator or you have updated your permissions, please try again."
            );
            assert_eq!(
                refusal.message, stated,
                "case {operation:?}: expected Athena's wording {stated:?}, got {:?}",
                refusal.message
            );
            assert!(
                !refusal.message.contains(principal) && !refusal.message.contains(work_group),
                "case {operation:?}: a refusal names neither the principal nor the resource, \
                 got {:?}",
                refusal.message
            );
        }
    }
}
