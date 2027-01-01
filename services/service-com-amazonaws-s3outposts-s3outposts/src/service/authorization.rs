// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for on the resource
//! it addresses — the decision every operation of this service takes BEFORE it reads or
//! writes anything.
//!
//! Every operation of this API is signed (`authSchemes` `[sigv4]`) and declares
//! `AccessDeniedException` among this service's common errors
//! (`smithy_query(query="service_info")`, HTTP 403, "Access was denied for this action"), and
//! on AWS that decision is taken at the IAM layer ahead of the service: a caller whose
//! policies do not allow the action it asked for is told it is not authorized, rather than
//! handed an answer — an empty page included, which a client testing a guardrail cannot tell
//! from a correct policy.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME place
//!    `sts:GetCallerIdentity` answers from ([`sts_store::resolve_request_caller`]) for a
//!    session credential, and from IAM's own `access_keys` map (the map `iam:GetUser` resolves
//!    a caller through) for a long-term key;
//! 2. **what it may do** — the identity-based policy documents in force on that principal and
//!    the permissions boundary that caps them, read through the IAM service's OWN accessors
//!    (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next call and deleting it lifts it again —
//!    and the SESSION POLICIES the mint of this very credential scoped it with
//!    ([`sts_store::session_scoping_documents`]): "the resulting session's permissions are the
//!    intersection of the role's identity-based policy and the session policies"
//!    (`AssumeRoleRequest$PolicyArns`), so a session policy takes permissions away and grants
//!    none of its own;
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the tree's
//!    one evaluation of those documents against `(action, resource, context)` and the one
//!    spelling of the sentences a refusal carries, so this service and every other one handed
//!    the same documents answer alike.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does. That is
//! the split every other gate in this tree makes, and the lookups stay in this crate for the
//! reason those keep theirs there: the IAM service crate depends on `service-common`, so the
//! shared crate cannot read IAM's store without a dependency cycle.
//!
//! ## Where the decision is taken
//!
//! FIRST in each operation's handler, before it reads or writes anything, and from the
//! REQUEST's own members — which is what names the resource the call addresses. Every
//! operation of this service declares `AccessDeniedException` in its own error channel, so the
//! refusal renders through the same serialization a handler-returned error of that shape takes,
//! and a refused call persists nothing: the gate runs before the store is even reached, so no
//! record is read, minted or changed on the way to a 403.
//!
//! ## The action and the resource
//!
//! The action is `<action namespace>:<OperationName>`, the namespace read off the request's
//! own resolved identity rather than restated — this service's `arnNamespace` and `sigv4Name`
//! alike (`s3-outposts`, `smithy_query(query="service_info")`) — so one statement scoped to
//! that namespace's actions covers every operation of this service and nothing outside it.
//!
//! The resource is the one the REQUEST addresses ([`Addressed`]), built from the request
//! alone so the decision cannot depend on whether that resource exists and a refused caller
//! learns nothing about what the account holds: the endpoint ARN family of this service, with
//! the wildcard a policy statement matches a whole family by standing in each position the
//! request does not name — every endpoint of every Outpost for a listing of the account's own
//! endpoints, every endpoint of one Outpost for a create or an Outpost-scoped listing, and
//! one endpoint for a delete. A call whose published action carries no resource type of its
//! own — the inventory listing, which reports the account's Outposts rather than a resource of
//! this service — is judged against IAM's own resource wildcard, which is what a statement
//! about such an action names.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to the account's own identity, which is not a principal
//!   the IAM store holds policies for — the position AWS account root credentials are in. Such
//!   a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no principal and no policy can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (In the assembled emulator the layer that
//! authenticates a request refuses such a credential before any handler runs.)
//!
//! ## What the request itself contributes to the decision
//!
//! A statement may be CONDITIONED, and a condition is decided against the keys the request
//! carries values for. A call of this service answers for the TAGS of the principal it speaks
//! for: `aws:PrincipalTag/<key>` holds "the tag attached to the principal making the request",
//! which for an assumed-role session is the `Tags` its `sts:AssumeRole` passed beside the tags
//! the role itself carries, the session's value winning where both name one key. Where the
//! account holds that tag set in full the family is DECLARED answered, so a clause over a tag
//! key the principal does not carry is decided as absent rather than left undecided. A clause
//! over any other key leaves its statement undecided, which withholds a grant and keeps a
//! refusal — the fail-closed reading [`::service_common::iam_authorization`] states.
//!
//! ## How a refusal is worded
//!
//! By what refused the call, in the two wordings this service's refusals are recorded in, each
//! spelled by the shared module rather than here:
//!
//! * an EXPLICIT `Deny` about the request, in a document that can be read, is a fact about
//!   THAT document, so the refusal names the principal, the action, the resource the request
//!   addressed and which document carried the deny
//!   ([`iam::not_authorized_by_identity_policy`] closed by the clause for the document:
//!   [`iam::IDENTITY_POLICY_EXPLICIT_DENY`], [`iam::SESSION_POLICY_EXPLICIT_DENY`] or
//!   [`iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY`]);
//! * every IMPLICIT deny — no `Allow` about the request in the principal's own documents, or
//!   one the permissions boundary does not also allow, or one the session policies do not also
//!   allow, or one whose `Condition` the request does not satisfy — names the principal alone
//!   ([`iam::not_authorized_to_perform_this_operation`]), so a caller learns from it only that
//!   the call was not permitted.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::AccessDeniedException;

/// The account's IAM records, as the IAM service itself names the store that holds them.
type IamRecords = iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State;

/// The condition-key FAMILY the calling principal's tags are named in, each member after the
/// tag key it carries: `aws:PrincipalTag/team` holds the value of the principal's tag `team`.
const PRINCIPAL_TAG_CONDITION_KEY_FAMILY: &str = "aws:PrincipalTag/";

/// The wildcard a policy statement's `Resource` element matches a whole family of resources
/// with, which is what stands in each position of an addressed ARN the request does not name.
const ANY_NAME: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// Which resource of this account one call of this service addresses — the resource the
/// documents in force are read for, and the one a refusal names.
#[derive(Debug, Clone, Copy)]
pub enum Addressed<'a> {
    /// Every endpoint of every Outpost: what a listing of the account's own endpoints
    /// addresses, since it is scoped by the account rather than by any one Outpost.
    EveryEndpoint,
    /// Every endpoint of the one Outpost named: what a create addresses — the endpoint it
    /// would mint carries no id yet — and what the Outpost-scoped listing addresses.
    EndpointsOf(&'a str),
    /// The one endpoint the `(Outpost, endpoint)` pair named addresses, as a delete does.
    Endpoint(&'a str, &'a str),
    /// No resource of this service: the inventory listing reports the account's Outposts,
    /// whose published action carries no resource type of its own, so a statement about it
    /// names IAM's own resource wildcard.
    NoResource,
}

impl Addressed<'_> {
    /// The ARN this addresses in `region`, in the endpoint ARN family this service mints its
    /// endpoint names in ([`crate::state::endpoint_arn`]), with [`ANY_NAME`] in each position
    /// the request does not name.
    fn arn(self, region: &str) -> String {
        let (outpost_id, endpoint_id) = match self {
            Self::EveryEndpoint => (ANY_NAME, ANY_NAME),
            Self::EndpointsOf(outpost_id) => (outpost_id, ANY_NAME),
            Self::Endpoint(outpost_id, endpoint_id) => (outpost_id, endpoint_id),
            // An action with no resource type of its own is granted on IAM's own wildcard and
            // on nothing narrower, so that is the resource the call is judged against.
            Self::NoResource => return ANY_NAME.to_string(),
        };
        crate::state::endpoint_arn(
            region,
            &crate::state::caller_account(),
            outpost_id,
            endpoint_id,
        )
    }
}

/// `Some(the modelled refusal)` when the policies in force on this caller do not let it
/// perform `operation` on what the request addressed, and `None` when they do.
///
/// Call it FIRST in a handler, before anything is read, minted or written: a refused call
/// persists nothing and reports nothing about what the account holds.
///
/// `operation` is the operation's own name ([`smithy_server_runtime::Operation::NAME`]), from
/// which the action asked about is built; `addressed` is what the request addressed.
#[must_use]
pub fn denial<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    addressed: Addressed<'_>,
) -> Option<AccessDeniedException> {
    // The namespace is read off the request's own resolved identity rather than restated, so
    // the action a refusal names cannot drift from the name the request signed with.
    let action = iam::iam_action(ctx.identity().signing_name(), operation);
    let resource = addressed.arn(&crate::state::request_region(ctx.parts()));
    let caller = caller(engine, ctx);
    decide(&caller, &action, &resource)
        .err()
        .map(|message| AccessDeniedException {
            message: Some(message),
        })
}

/// IAM's decision about `action` on `resource` for `caller`, and the sentence a refusal
/// carries.
///
/// IAM's own order: an explicit `Deny` in a document that CAN be read refuses the request
/// whatever else the principal carries; otherwise a grant is needed, which a caller this gate
/// does not bound has by definition (see the module docs); and a grant is capped BOTH by the
/// session policies the credential was minted with, since "the resulting session's permissions
/// are the intersection of the role's identity-based policy and the session policies"
/// (`AssumeRoleRequest$PolicyArns`), AND by the permissions boundary, since "a permissions
/// boundary sets the maximum permissions that an identity-based policy can grant" (IAM,
/// permissions boundaries). Each cap takes permissions away and grants none of its own, so a
/// call only a cap allows is refused as if that cap had allowed nothing.
fn decide(caller: &Caller, action: &str, resource: &str) -> Result<(), String> {
    let context = caller.principal_tag_conditions();
    let published = caller.published_condition_keys();
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, and this service publishes no resource-based policy of its own — the model
    // declares no policy operation and no policy member — so the decision rests on the action,
    // the resource and the condition keys the request carries.
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(&published);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // An explicit `Deny` in a readable document refuses whatever any `Allow` says, so a grant
    // this emulator cannot read only lifts the DEFAULT deny of a request no readable statement
    // allows (see the module docs).
    let granted = identity_said != Decision::Denied
        && (identity_said == Decision::Allowed || caller.identity_is_unbounded());
    let scoped = caller.scope.decision(&request);
    let capped = match caller.boundary.as_ref() {
        Some(boundary) => iam::identity_decision(::std::slice::from_ref(boundary), &request),
        // The account's own credential carries no ceiling, and neither does a principal that
        // was never given one.
        None => Decision::Allowed,
    };
    if granted && scoped == Decision::Allowed && capped == Decision::Allowed {
        return Ok(());
    }
    // An explicit deny is a fact about the document that carries it, and needs a different fix
    // from a document that merely withheld the grant, so it is named for what it did; every
    // implicit deny — no grant at all, a cap that does not allow the call, a `Condition` the
    // request does not satisfy — is the one sentence naming the principal alone.
    let reason = if identity_said == Decision::Denied {
        iam::IDENTITY_POLICY_EXPLICIT_DENY
    } else if scoped == Decision::Denied {
        iam::SESSION_POLICY_EXPLICIT_DENY
    } else if capped == Decision::Denied {
        iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY
    } else {
        return Err(iam::not_authorized_to_perform_this_operation(&caller.arn));
    };
    Err(iam::not_authorized_by_identity_policy(
        &caller.arn,
        action,
        resource,
        reason,
    ))
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal a policy may name IT by: the session ARN STS reports,
    /// and the ARN of the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// The session policy documents the mint of this credential scoped it with, as they read
    /// at the instant of this request. Empty for a credential no mint scoped.
    scope: sts_store::ScopingPolicies,
    /// The tags the principal carries: the session tags STS recorded on the credential's mint,
    /// and the tags the IAM identity behind it holds itself ([`Caller::read_tags_of`]).
    tags: Vec<(String, String)>,
    /// Set when those tags are the WHOLE set the principal carries — a session this emulator's
    /// STS registry holds, or an identity the IAM store does — which is what lets a clause over
    /// a tag key the principal does NOT carry be decided rather than left undecided.
    tags_known: bool,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// The condition keys this caller's own TAGS answer: one `aws:PrincipalTag/<key>` per tag
    /// the principal carries (see the module docs).
    fn principal_tag_conditions(&self) -> Vec<(String, String)> {
        self.tags
            .iter()
            .map(|(key, value)| {
                (
                    format!("{PRINCIPAL_TAG_CONDITION_KEY_FAMILY}{key}"),
                    value.clone(),
                )
            })
            .collect()
    }

    /// The condition keys a decision about this caller DECLARES it answers, whether or not it
    /// carries a value for each: the principal-tag family, for a principal whose whole tag set
    /// the account holds. Every other key keeps the undecided reading, which grants nothing
    /// and refuses nothing.
    fn published_condition_keys(&self) -> Vec<&'static str> {
        if self.tags_known {
            vec![PRINCIPAL_TAG_CONDITION_KEY_FAMILY]
        } else {
            Vec::new()
        }
    }

    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, the permissions boundary that caps it, and the tags it
    /// itself carries.
    fn read_policies_of(&mut self, store: &IamRecords, identity_arn: &str) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
        self.read_tags_of(store, identity_arn);
    }

    /// Add the tags the IAM identity `identity_arn` ITSELF carries to the ones the credential's
    /// mint attached, which together are what `aws:PrincipalTag/<key>` answers.
    ///
    /// Read through the IAM service's own reader of a resource's tag set, the one its tagging
    /// calls write. One key holds one value and a session tag is the more specific of the two,
    /// so where both name one tag the SESSION's value stands; which two keys name one tag is
    /// IAM's own comparison for a principal's tags, read without case.
    ///
    /// A tag set the account holds is known in FULL, so the family is published from here on
    /// ([`Self::published_condition_keys`]).
    fn read_tags_of(&mut self, store: &IamRecords, identity_arn: &str) {
        let Some(held) = store.resource_tags(identity_arn) else {
            return;
        };
        for tag in held {
            if !self
                .tags
                .iter()
                .any(|(key, _)| iam_store::TagListTarget::Principal.same_tag_key(key, &tag.key))
            {
                self.tags.push((tag.key.clone(), tag.value.clone()));
            }
        }
        self.tags_known = true;
    }
}

/// The principal this request speaks for, with every policy document in force on the
/// credential it presented.
///
/// Resolving the caller goes through STS's own resolution, which materialises the session
/// expiries the clock has already made due before it answers: that write is owed at the same
/// instant whether or not anybody called.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    // Who the credential speaks for AND what its mint scoped it to, read together from the
    // session registry: the scope travels with the credential, so the only thing a later
    // request carries is where it has to be read from.
    let resolved = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_request_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
            sts_store::ambient_identity(),
        )
        .map(|caller| {
            (
                caller.identity,
                caller.session_policies,
                caller.tags,
                // A session this registry HOLDS carries a tag set that is known in full; a
                // long-term key names no session, so nothing is known of its tags from here.
                caller.kind.is_some(),
            )
        }),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which no mint scoped.
        None => Ok((
            sts_store::ambient_identity(),
            sts_store::SessionPolicies::default(),
            Vec::new(),
            false,
        )),
    };
    // An expired session credential speaks for nobody: it carries no document, so every action
    // it asks for falls to the default deny — and the refusal names the credential's STATE
    // rather than the key id that was presented, which this module never quotes back.
    let Ok((identity, session_policies, tags, tags_known)) = resolved else {
        return Caller {
            arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
            ..Caller::default()
        };
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        // The inline document the mint passed scopes the credential whether or not an IAM
        // store is there; where there is one, the scope is re-read below so a managed session
        // policy counts at the version in force NOW.
        scope: sts_store::session_scoping_documents(None, &session_policies),
        tags,
        tags_known,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // What the mint scoped this credential to, as the documents read at the instant of this
    // request: a managed session policy stands for its DEFAULT version, so one edited since the
    // mint scopes by what it says now.
    caller.scope = sts_store::session_scoping_documents(Some(&store), &session_policies);
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller through),
    // so a request signed with one speaks for THAT user and is judged on the user's policies
    // rather than served as the account. A key the IAM store does not hold either really is the
    // account's own published credential.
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
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// What this gate decides, and the sentence it words a refusal with — driven end to end over
/// this service's own wire, with the role, its documents and the session held by the IAM and
/// STS services mounted on the SAME engine.
#[cfg(test)]
mod tests;
