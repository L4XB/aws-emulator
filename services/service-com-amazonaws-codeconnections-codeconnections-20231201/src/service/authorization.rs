// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step every operation takes BEFORE it reads or writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what the
//! handler would do, so a caller whose identity-based policies do not grant the action is
//! told it is not authorized rather than told anything about the resource the request
//! named, and the call performs nothing: nothing is created, nothing is changed, and
//! nothing of the addressed resource is reported. The refusal is `AccessDeniedException`
//! (HTTP 403) — a shape this service's model declares and most of its operations list,
//! answered through the one error channel every operation of this crate returns through
//! ([`crate::scaffolded::Scaffolded::AccessDenied`]), so one status and one code answer it
//! whichever operation was called.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same record
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one
//!    the caller reads back for the credentials it signed with), else the IAM user that
//!    owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for
//!    that principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors (`principal_policies`, `permissions_boundary_document`),
//!    where the collection rule itself lives — so a document `iam:PutRolePolicy` wrote
//!    takes effect on the next request and deleting it lifts it again;
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the ONE
//!    shared evaluation of those documents against `(action, resource, condition context)`
//!    and the one sentence a refusal is stated with, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an
//!    `Allow` about the request grants it, and with neither the request falls to IAM's
//!    default deny.
//!
//! ## The action and the resource
//!
//! The action is `codeconnections:<OperationName>` ([`ACTION_PREFIX`] is this service's
//! `arnNamespace`, `smithy_query(query="service_info")`, which is also the namespace every
//! ARN it mints carries), so one statement scoped to that namespace's actions covers every
//! operation of this service and nothing outside it.
//!
//! The resource is the one the REQUEST addresses: the ARN its input names (a connection, a
//! host, a repository link, or the resource a tagging call names), and — for an operation
//! that addresses no resource of its own, a create whose resource has no ARN yet, a
//! listing, or a sync configuration, which this API addresses by a `(SyncType,
//! ResourceName)` pair rather than by an ARN — every resource of this service in the
//! caller's account and Region ([`account_resources`]).
//!
//! ## The condition context
//!
//! A statement's `Condition` is part of its grant, so the decision is taken with the keys
//! this gate can answer for ([`PUBLISHED_CONDITION_KEYS`]): `aws:ResourceTag/<key>` for
//! the tags the addressed resource HOLDS, read out of this service's own store,
//! `aws:RequestTag/<key>` with `aws:TagKeys` for the tags the request itself NAMES, and
//! the keys the request publishes of its own ([`RequestContext::service_keys`]) — for this
//! service, the provider a request asks for ([`PROVIDER_TYPE_KEY`]). A key outside that
//! set leaves its statement undecided, which never grants and never weakens a deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings do. That is
//! the same split every other gate in this tree makes, and the lookups stay in this crate
//! for the reason those keep theirs there: hoisting them into `service-common` would make
//! every service that depends on that crate link the IAM and STS service crates. WHICH IAM
//! ENTITY a principal ARN names carries no such dependency, so it is read through the
//! shared [`::service_common::iam_role`] rather than parsed again here.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the IAM store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for is refused. (A session the
//! authenticating layer has already refused never reaches a handler at all.)

#[cfg(test)]
mod tests;

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{AccessDeniedException, Tag};

/// This service's IAM action prefix: an action is `codeconnections:<OperationName>`, whose
/// namespace is this service's `arnNamespace` (`smithy_query(query="service_info")`) — the
/// same string every ARN this service mints spells.
pub const ACTION_PREFIX: &str = "codeconnections";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The condition key a request reports the PROVIDER it asks for under, in this service's
/// own key namespace: the value of the member that names it (`CreateConnection$ProviderType`
/// and `CreateHost$ProviderType`, "the name of the external provider where your third-party
/// code repository is configured"), so a grant written against it admits exactly the
/// providers the account means to have connections and hosts for.
pub const PROVIDER_TYPE_KEY: &str = "codeconnections:ProviderType";

/// The condition keys this gate can answer for, whether or not a request carries a value
/// for each: the global tag families, written up to and including the separator their
/// members are named after, beside the keys the REQUEST itself publishes
/// ([`RequestContext::service_keys`]). A key outside that set leaves its statement
/// undecided, which never grants and never weakens a deny.
const PUBLISHED_CONDITION_KEYS: &[&str] =
    &["aws:RequestTag/", "aws:ResourceTag/", "aws:TagKeys"];

/// What ONE request states about itself for the condition keys: the tags it names, and the
/// values of this service's own condition keys its members decide.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestContext<'a> {
    /// The tags the request APPLIES, as a `Tags` member carries them.
    pub applied_tags: &'a [Tag],
    /// The tag keys the request NAMES without a value, as `UntagResource$TagKeys` carries
    /// them: `aws:TagKeys` answers them exactly as it answers the keys of applied tags.
    pub named_tag_keys: &'a [String],
    /// This service's own condition keys the request states a value for, as `(key, value)`
    /// pairs — [`PROVIDER_TYPE_KEY`] for a request that asks for a connection or a host.
    /// A key named here is one the request knows in full, so it is published with the tag
    /// families.
    pub service_keys: &'a [(&'a str, String)],
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]), `resource` the ARN the request ADDRESSES
/// and `request` what the request states about itself for the condition keys.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the refusal otherwise, which each operation answers through its error
/// channel. Call it BEFORE the store is read or written, and with the ARN built from what
/// the request carried rather than one resolved from a stored record, so the decision does
/// not depend on whether that resource exists — which is also what keeps a refused call
/// from telling an unauthorized caller whether it does.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises
/// the session expiries the clock has already made due; that write is owed at the same
/// instant whether or not anybody called, which is why a REPORTING operation of this
/// service may take this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    request: RequestContext<'_>,
) -> Result<(), AccessDeniedException> {
    let action = format!("{ACTION_PREFIX}:{operation}");
    let context = condition_context(engine, resource, request);
    let published: Vec<&str> = PUBLISHED_CONDITION_KEYS
        .iter()
        .copied()
        .chain(request.service_keys.iter().map(|(key, _)| *key))
        .collect();
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this service publishes no resource-based policy of its own — the
    // model declares no policy operation and no policy member — so the decision below
    // rests on the action, the resource and the condition context.
    let decided = iam::Request::new(&action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(&published);
    let identity_said = iam::identity_decision(&caller.documents, &decided);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow is
    // not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &decided) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(not_authorized(&caller.arn, &action, resource, &reason));
    }
    Ok(())
}

/// The ARN a request that addresses no single resource of its own is judged against: every
/// resource of this service in the caller's account and the Region the call was signed for.
///
/// A create mints a resource that has no ARN yet, a listing names none, and a sync
/// configuration is addressed by a `(SyncType, ResourceName)` pair rather than by an ARN, so
/// what IAM evaluates for each is the collection the action reaches — built through the same
/// ARN builder every resource ARN this service mints comes from, so a policy scoped to this
/// account's `codeconnections` resources covers it.
#[must_use]
pub fn account_resources(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::engine::emulator_arn(ACTION_PREFIX, &crate::state::request_region(ctx.parts()), "*")
}

/// The ARN of the repository link `repository_link_id` names, for an operation whose input
/// carries the link's ID rather than its ARN.
///
/// Built from the request's own id through the same builder `CreateRepositoryLink` mints
/// `RepositoryLinkArn` with, so the resource this gate judges is the one that link is
/// addressed by — and built WITHOUT resolving the id against the store, so the decision does
/// not depend on whether the link exists.
#[must_use]
pub fn repository_link_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    repository_link_id: &str,
) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        &crate::state::request_region(ctx.parts()),
        &format!("repository-link/{repository_link_id}"),
    )
}

/// The condition keys this request carries values for: the tags the addressed resource
/// HOLDS, the tags the request itself names, and this service's own keys the request states.
fn condition_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource: &str,
    request: RequestContext<'_>,
) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = resource_tags(engine, resource)
        .into_iter()
        .map(|(key, value)| (format!("aws:ResourceTag/{key}"), value))
        .collect();
    for tag in request.applied_tags {
        context.push((format!("aws:RequestTag/{}", tag.key), tag.value.clone()));
        // `aws:TagKeys` carries one value per key the request names, which is what IAM's
        // set qualifiers compare against.
        context.push(("aws:TagKeys".to_string(), tag.key.clone()));
    }
    for key in request.named_tag_keys {
        context.push(("aws:TagKeys".to_string(), key.clone()));
    }
    for (key, value) in request.service_keys {
        context.push(((*key).to_string(), value.clone()));
    }
    context
}

/// The tags the resource `resource` names HOLDS, as `(key, value)` pairs, and none for a
/// request that addresses no single resource or whose resource this account does not hold.
///
/// A READ of this service's own store, taken and given up again BEFORE the operation runs,
/// so it changes nothing a later caller sees — and it is what makes an `aws:ResourceTag`
/// condition decide in the allow direction: a grant scoped to a tagged resource covers the
/// request exactly when that resource carries the tag the grant names. Every taggable
/// resource of this service is resolved through the store's own one lookup
/// ([`crate::state::ComAmazonawsCodeconnectionsCodeconnections20231201State::tags_for_resource`]),
/// so a resource kind this service persists later is covered there rather than by a second
/// reading here.
fn resource_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource: &str,
) -> Vec<(String, String)> {
    // A collection ARN addresses no resource, so there is no resource tag: a clause a
    // statement states over one is then decided against a request that carries no value for
    // it rather than left unanswered.
    if resource.ends_with(":*") || resource.ends_with("/*") {
        return Vec::new();
    }
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    store
        .tags_for_resource(resource)
        .map(|tags| {
            tags.iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it — worded by the one statement of that
/// sentence every authorizing service in this tree reads
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]). Every value
/// in it comes from the request and from the stored policies: the principal from the
/// credential the request presented, the action from the operation it named, the resource
/// from the ARN it addressed.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(iam::not_authorized_by_identity_policy(
            principal, action, resource, reason,
        )),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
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
        Err(expired) => {
            let _ = expired;
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        ..Caller::default()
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
