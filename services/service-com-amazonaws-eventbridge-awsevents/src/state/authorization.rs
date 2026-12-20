// SPDX-License-Identifier: CC0-1.0

//! WHO a publication speaks for, and whether the policies in force let that principal
//! put events onto the bus its entry names.
//!
//! Publishing an event is the action [`PUT_EVENTS_ACTION`] on the event bus the entry
//! names, so it is authorized the way AWS authorizes any call on a resource: against the
//! calling principal's identity-based policies and the bus's own resource policy
//! together, at the instant of the call. Nothing is cached — a grant just written grants
//! immediately, and one just revoked stops granting immediately.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the IAM
//!    store of the same shared engine, which holds both halves of that question: the
//!    registry `iam:CreateAccessKey` wrote for a long-term key, and the role-session
//!    record the minting operation left for a temporary one. So the principal a refusal
//!    blames is the one the account really holds for the credential the request signed
//!    with.
//! 2. **what the caller may do at all** — the identity-based documents the IAM store holds
//!    for that principal, read through IAM's own `principal_policies` accessor so this
//!    service sees exactly what `PutUserPolicy`/`AttachRolePolicy` wrote.
//! 3. **what the BUS's own document says** — the policy `PutPermission` installs and
//!    `DescribeEventBus` reports ([`BusPolicy::document`]).
//!
//! The decision itself is [`::service_common::iam_authorization`], the tree's ONE
//! evaluation of policy documents against `(action, resource, principal)`, so this service
//! and every other one handed the same documents decide alike. The statements are evaluated
//! with the publication's own condition context
//! ([`publication_condition_context`]), so a statement scoped to one event's `Source`
//! decides that event and no other.
//!
//! ## The rule
//!
//! In IAM's own order: an explicit `Deny` about the publication — in the bus's policy or in
//! an identity-based document — refuses it, whatever any grant says. Otherwise the
//! publication needs a grant: an `Allow` about it in the caller's identity-based policies,
//! or one in the bus's policy that names the CALLER. With neither the publication is
//! refused, which is IAM's implicit deny, and nothing of the request is published.
//!
//! A statement that names the ACCOUNT rather than the caller (the account's root ARN, or
//! the bare account id that stands for it) delegates to the account rather than granting:
//! "you must also attach an identity-based policy" to the principal. So the account
//! spellings decide a `Deny` — which covers every principal of the account — and never make
//! a grant on their own.
//!
//! ## What the MINT of a temporary credential capped
//!
//! A credential a role session presents carries, beside the role whose policies are in force
//! on it, the SESSION POLICIES the mint passed: "the resulting session's permissions are the
//! intersection of the role's identity-based policy and the session policies"
//! (`AssumeRoleRequest$PolicyArns`, the token service's model). Such a document takes
//! permissions away and grants none of its own, so a call the role's own documents allow and
//! the scope does not is refused — the clause
//! [`::service_common::iam_authorization::no_session_policy_allows`] names — and an explicit
//! `Deny` in it refuses whatever any grant says. The scope travels with the session record the
//! mint left ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::SessionPolicies`])
//! and is read here through that service's own resolution, so a managed session policy counts
//! at the version in force at the instant of THIS request. A credential no mint scoped — every
//! long-term access key — is capped by nothing.
//!
//! Every gate of this service decides that cap through one reading
//! ([`CallerDocuments::refusal_reason`]), so the rule-addressing gate
//! (`super::rule_authorization`), the hand-over gate (`super::pass_role`) and the publication
//! gate below cannot cap one credential differently.
//!
//! ## The two callers that are not IAM principals
//!
//! * **The account's own published credential**, which is the position AWS account root
//!   credentials are in: the IAM store holds no policies for it and the account has full
//!   control of its own buses, so such a publication is allowed — while an explicit `Deny`
//!   in the bus's policy still refuses it. An emulated AWS service publishing its own
//!   events through the in-process callback signs with that credential, so a service's own
//!   events are never refused for want of a grant.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   is owned by AWS, not by the account, so the account's store holds no document for it;
//!   refusing on evidence this emulator does not have would deny access AWS permits, so
//!   such a principal is allowed where the readable documents neither grant nor deny.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    session_scoping_documents, PreparedScopingPolicies, ScopingPolicies,
};
use ::service_common::iam_authorization::{self as iam, Decision};

use super::*;

/// The principal a request speaks for, and everything the decision is made from.
///
/// Resolved once per request, BEFORE this service's own store is locked, so the STS and
/// IAM stores are never reached while this service's state guard is held.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    pub arn: String,
    /// Every spelling of the principal a policy may name IT by: the ARN STS reports, and
    /// the ARN of the IAM role behind an assumed-role session. These decide a GRANT.
    pub principals: Vec<String>,
    /// The spellings that name the ACCOUNT the principal belongs to rather than the
    /// principal: they decide a deny and never grant (see the module docs).
    pub account_principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    pub documents: Vec<String>,
    /// The session policy documents the mint of THIS request's credential scoped it with, as
    /// they read at the instant of this request. Empty for a credential no mint scoped —
    /// every long-term access key — which is a credential capped by nothing (see the module
    /// docs).
    pub scope: ScopingPolicies,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    pub account_credential: bool,
    /// Set when the principal carries a policy whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    pub unreadable_attachment: bool,
}

impl Caller {
    /// Every spelling a DENY is decided against: the principal's own and its account's,
    /// because a statement denying the account denies each of its principals.
    fn denied_spellings(&self) -> Vec<String> {
        let mut named = self.principals.clone();
        named.extend(self.account_principals.iter().cloned());
        named
    }

    /// Whether the policies in force need to be consulted at all for this caller: the
    /// account's own credential carries no identity-based documents, so with no resource
    /// policy on the bus there is no document that could state anything about the
    /// publication.
    #[must_use]
    pub fn decided_by_no_document(&self) -> bool {
        self.account_credential
    }

    /// Whether nothing the IDENTITY-BASED half of a decision found can refuse this caller
    /// once no readable document denies the action: the account's own published credential,
    /// which the IAM store holds no policies for, and a principal carrying an attachment whose
    /// document this emulator cannot read (see the module docs). Each of them still meets the
    /// cap the mint of its credential passed, which is a document this emulator DOES hold.
    #[must_use]
    pub fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// This caller's documents READ ONCE, for a gate that decides several requests against
    /// them — one action on each of the resources one call addresses.
    #[must_use]
    pub fn prepare(&self) -> CallerDocuments {
        CallerDocuments {
            documents: iam::prepare_documents(&self.documents),
            scope: self.scope.prepare(),
            identity_is_unbounded: self.identity_is_unbounded(),
        }
    }

    /// Which of IAM's rules withholds `request` from this caller, as the CLAUSE a refusal
    /// closes with, or `None` when the documents in force permit it — the one reading every
    /// gate of this service takes ([`CallerDocuments::refusal_reason`]).
    ///
    /// `action` is the fully qualified action `request` asks for, which the clause names when
    /// a document withheld the grant rather than denying it outright.
    #[must_use]
    pub fn refusal_reason(&self, request: &iam::Request<'_>, action: &str) -> Option<String> {
        self.prepare().refusal_reason(request, action)
    }
}

/// One caller's documents with each of them READ ONCE: the identity-based documents in force
/// on the principal and the scope the mint of its credential passed.
///
/// The form [`iam::prepare_documents`] exists for, so a gate deciding one call over SEVERAL
/// resources pays a statement walk per resource rather than a parse of every document in force
/// per resource.
#[derive(Debug, Clone)]
pub struct CallerDocuments {
    /// The identity-based documents in force on the principal, parsed.
    documents: Vec<iam::PreparedDocument>,
    /// The session policies in force on the credential, parsed.
    scope: PreparedScopingPolicies,
    /// Carried over from [`Caller::identity_is_unbounded`].
    identity_is_unbounded: bool,
}

impl CallerDocuments {
    /// Which of IAM's rules withholds `request`, as the clause a refusal closes with, or
    /// `None` when the documents in force permit it.
    ///
    /// IAM's own order: an explicit `Deny` about the call in an identity-based document
    /// refuses it whatever grants it; otherwise the call needs an `Allow` about it in those
    /// documents, which a caller the identity half does not bound has by definition; and the
    /// grant is CAPPED by the session policies the mint of the credential passed, since a
    /// session's permissions are the intersection of the identity's own policies and that
    /// scope — so a call only the scope allows is refused as if the scope had allowed nothing,
    /// and an explicit `Deny` in it refuses outright.
    ///
    /// The clause names the document that decided: the one carrying an explicit deny, or — for
    /// a call nothing denied — the one that WITHHELD the grant, which is the principal's own
    /// documents where nothing granted the call and the mint's scope where they granted it and
    /// the scope did not.
    #[must_use]
    pub fn refusal_reason(&self, request: &iam::Request<'_>, action: &str) -> Option<String> {
        let stated = iam::identity_decision_prepared(&self.documents, request);
        if stated == Decision::Denied {
            return Some(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string());
        }
        let granted = stated == Decision::Allowed || self.identity_is_unbounded;
        self.cap_reason(request, action, granted)
    }

    /// What the principal's OWN identity-based documents say about `request`, over documents
    /// already read: the half of the decision a gate that also reads a RESOURCE-based policy
    /// takes on its own, before it asks what the mint's scope makes of the grant
    /// ([`Self::cap_reason`]).
    #[must_use]
    pub fn identity_decision(&self, request: &iam::Request<'_>) -> Decision {
        iam::identity_decision_prepared(&self.documents, request)
    }

    /// The clause for a call a grant was found for somewhere OTHER than the principal's own
    /// identity-based documents — the resource policy of what it addresses — or for one they
    /// granted: what the mint's scope makes of it, and `None` where the scope permits a call
    /// something granted.
    ///
    /// `granted` is whether any document in force granted the call; the scope grants nothing of
    /// its own, so a call nothing granted is refused whatever the scope says about it.
    #[must_use]
    pub fn cap_reason(
        &self,
        request: &iam::Request<'_>,
        action: &str,
        granted: bool,
    ) -> Option<String> {
        let scoped = self.scope.decision(request);
        if granted && scoped == Decision::Allowed {
            return None;
        }
        Some(if scoped == Decision::Denied {
            iam::SESSION_POLICY_EXPLICIT_DENY.to_string()
        } else if !granted {
            iam::no_identity_policy_allows(action)
        } else {
            iam::no_session_policy_allows(action)
        })
    }
}

/// Who this request speaks for, resolved from the access key id it signed with.
///
/// The question "which principal does this access key id speak for" is one about the
/// account's IDENTITIES, and the IAM store of the same shared engine answers both halves
/// of it: a long-term key through the registry `iam:CreateAccessKey` wrote, and a
/// TEMPORARY credential of a role session through the record the minting operation left
/// there ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::RoleSessionRecord`],
/// which exists so a service deciding an authorization can reach the role a session is
/// of). So no other service's store is consulted here.
///
/// A key the account holds no live record for is the account's OWN published credential,
/// which is the same reading every service of this emulator takes of one: whether a
/// credential verifies at all is the emulator's authentication layer's decision, taken
/// from the credential store before any handler runs, so a credential that has been
/// withdrawn never reaches this function.
///
/// Call it before locking this service's store (see [`Caller`]).
pub fn request_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let Some(iam) = iam_state(engine) else {
        // No IAM store on this engine: the account holds no identity for the key to
        // speak for, so the request is the account's own.
        return account_caller();
    };
    let store = iam.lock();
    let now = ::aws_smithy_types::DateTime::from(SystemTime::now());
    // A temporary credential of a role session: the principal is the SESSION, and the
    // policies in force are the ROLE's ("the temporary security credentials … have the
    // permissions of the role", `AssumeRole`). The role's own ARN is also a spelling a
    // policy names the caller by, so a statement about the role decides the session.
    if let Some(session) = store.role_session(&access_key_id, now) {
        let mut caller = named_caller(&session.session_arn);
        if !caller.principals.contains(&session.role_arn) {
            caller.principals.push(session.role_arn.clone());
        }
        let role_arn = session.role_arn.clone();
        // What the MINT of this very credential capped it to, read through the token
        // service's own resolution of a scope: a managed session policy stands for its
        // DEFAULT version, so one edited since the mint caps by what it says now (see the
        // module docs).
        let scope = session.scope.clone();
        caller.scope = session_scoping_documents(Some(&store), &scope);
        read_documents(&store, &role_arn, &mut caller);
        return caller;
    }
    // A long-term access key speaks for the IAM user that holds it, which is the identity
    // `sts:GetCallerIdentity` reports for it.
    let user_arn = store
        .access_keys
        .get(&access_key_id)
        .and_then(|record| store.users.get(&record.user_key))
        .map(|user| user.arn.clone());
    match user_arn {
        Some(user_arn) => {
            let mut caller = named_caller(&user_arn);
            read_documents(&store, &user_arn, &mut caller);
            caller
        }
        None => account_caller(),
    }
}

/// The caller a request presenting the account's own published credential speaks for: the
/// principal `sts:GetCallerIdentity` reports for it, which the IAM store holds no
/// policies for (see the module docs).
fn account_caller() -> Caller {
    Caller {
        account_credential: true,
        ..named_caller(&caller_principal())
    }
}

/// The caller `arn` names, with the spellings that name its ACCOUNT beside it and no
/// documents read yet.
fn named_caller(arn: &str) -> Caller {
    let mut account_principals = iam::account_principals(arn);
    if account_principals.is_empty() {
        account_principals = vec![account_root_arn(::engine::emulator_account_id())];
    }
    Caller {
        arn: arn.to_string(),
        principals: vec![arn.to_string()],
        account_principals,
        ..Caller::default()
    }
}

/// Read the identity-based documents in force on the IAM identity `identity_arn` onto
/// `caller`, through IAM's own accessor — so this service sees exactly what
/// `PutUserPolicy`/`AttachRolePolicy` wrote, and a document it cannot read is recorded as
/// such rather than counted as absent.
fn read_documents(
    store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::ComAmazonawsIamAwsidentitymanagementv20100508State,
    identity_arn: &str,
    caller: &mut Caller,
) {
    if let Some(policies) = store.principal_policies(identity_arn) {
        caller.documents = policies.documents;
        caller.unreadable_attachment = !policies.uncarried.is_empty();
    }
}

/// The ARN of an account's root user, the spelling that stands for the whole account in a
/// policy's `Principal` element.
fn account_root_arn(account: &str) -> String {
    format!("arn:aws:iam::{account}:root")
}

/// The `AccessDeniedException` message a publication onto the bus `bus_arn` names earns
/// when the policies in force do not permit it, or `None` when they do.
///
/// `policy` is the bus's own resource policy document, when it carries one, and `context`
/// the publication's condition context ([`publication_condition_context`]). The decision is
/// the module docs' rule: an explicit deny in either half refuses, otherwise one of the two
/// halves has to grant.
#[must_use]
pub fn publication_denial(
    caller: &Caller,
    bus_arn: &str,
    policy: Option<&str>,
    context: &[(String, String)],
) -> Option<String> {
    let denied = caller.denied_spellings();
    // Every spelling of the caller, the account ones included: this is the comparison a
    // DENY is decided under, because a statement denying the account denies each of its
    // principals.
    let denying = iam::Request::new(PUT_EVENTS_ACTION, bus_arn, &denied)
        .with_context(context)
        .with_published_keys(&PUBLICATION_CONDITION_KEYS);
    // The caller's own spellings only: this is the comparison a GRANT is decided under,
    // because naming the account delegates rather than grants.
    let granting = iam::Request::new(PUT_EVENTS_ACTION, bus_arn, &caller.principals)
        .with_context(context)
        .with_published_keys(&PUBLICATION_CONDITION_KEYS);

    // An explicit deny wins over every grant, including the account's own credential.
    if policy.is_some_and(|document| iam::resource_decision(document, &denying) == Decision::Denied)
    {
        return Some(explicit_resource_policy_deny(
            &caller.arn,
            PUT_EVENTS_ACTION,
            bus_arn,
        ));
    }
    // The account's own published credential holds no IAM policies, and the account owns
    // its own buses (see the module docs). No mint scoped it either, so there is no cap to
    // read for it.
    if caller.account_credential {
        return None;
    }
    let prepared = caller.prepare();
    match prepared.identity_decision(&granting) {
        Decision::Denied => {
            return Some(super::not_authorized(
                &caller.arn,
                PUT_EVENTS_ACTION,
                bus_arn,
                "with an explicit deny in an identity-based policy",
            ))
        }
        // A grant still meets the cap the mint of this credential passed: a session's
        // permissions are the intersection of the identity's own policies and its session
        // policies, so a publication the scope does not allow is refused here.
        Decision::Allowed => {
            return prepared
                .cap_reason(&granting, PUT_EVENTS_ACTION, true)
                .map(|reason| {
                    super::not_authorized(&caller.arn, PUT_EVENTS_ACTION, bus_arn, &reason)
                })
        }
        Decision::NotStated => {}
    }
    // A grant in the BUS's own policy names this principal directly, which is a permission
    // of its own: "the resource-based policy and the identity-based policy are evaluated
    // together, and access is granted if either allows it" — capped by the mint's scope for
    // the same reason the identity half is.
    let granted = policy
        .is_some_and(|document| iam::resource_decision(document, &granting) == Decision::Allowed)
        // A grant this emulator cannot read is not evidence of a refusal (see the module
        // docs), so a principal carrying one is allowed where the readable documents neither
        // grant nor deny.
        || caller.unreadable_attachment;
    let reason = prepared.cap_reason(&granting, PUT_EVENTS_ACTION, granted)?;
    Some(super::not_authorized(
        &caller.arn,
        PUT_EVENTS_ACTION,
        bus_arn,
        &reason,
    ))
}
