// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step every operation runs BEFORE it reads or writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the request's
//! own input, so a caller whose policies do not grant the action is told it is not authorized
//! rather than told anything about the private CA it named, and the call performs nothing.
//! This service's model declares no error shape for that decision — no operation lists an
//! access error (`smithy_query(query="digest")`) — because the refusal is the AWS COMMON
//! `AccessDeniedException`, answered by the layer ahead of a service's own code. Every wire
//! protocol this service's model declares (`smithy_query(query="service_info")`) discriminates
//! a failure by the error type in the body rather than by the transport status, so whichever
//! one a request names, the refusal travels with this service's client-error status
//! ([`crate::scaffolded::ACCESS_DENIED_STATUS`]) under the error code
//! [`crate::scaffolded::ACCESS_DENIED_CODE`], through
//! [`crate::scaffolded::Scaffolded::AccessDenied`].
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
//!    collection rule itself lives — so a policy `iam:PutUserPolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)` under the request's condition context,
//!    so this service and every other one handed the same documents answer alike: an
//!    explicit `Deny` wins, otherwise an `Allow` about the request grants it, and with
//!    neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor its wording does. That is the
//! split every other gate in this tree makes (AWS Certificate Manager, AWS Secrets Manager,
//! Amazon OpenSearch Service, CloudWatch RUM), and the lookups stay in the service crate for
//! the reason those keep theirs there: hoisting them into `service-common` would make every
//! service that depends on that crate link the IAM and STS service crates. WHICH IAM ENTITY a
//! principal ARN names carries no such dependency, so it is read through the shared
//! [`::service_common::iam_role`] rather than parsed again here.
//!
//! ## The action, the resource and the condition keys
//!
//! An action of this service is `acm-pca:<ActionName>` ([`ACTION_PREFIX`] is this service's
//! `arnNamespace`, `smithy_query(query="service_info")`), so a policy decides each action
//! separately; nothing here is keyed on which operation asked, because WHICH action a call is
//! judged against is named at each handler's own call site. That action is the operation's own
//! name only where the operation's documentation says nothing else: where the model names the
//! action(s) the call is checked against, those are the decisions the handler takes — reading
//! an issued certificate back takes `acm-pca:GetCertificate` beside the issuance, and creating
//! replicas of a multi-Region CA takes `acm-pca:CreateCertificateAuthorityReplica` on the
//! primary plus the per-Region decisions [`authorize_replicas`] enumerates, neither of which
//! is the name of an operation that asks for them.
//!
//! The resource is the private CA the request NAMES — the ARN its `CertificateAuthorityArn`
//! (or a policy operation's `ResourceArn`) carries, taken from the request rather than
//! resolved from a stored record, which is what keeps the decision independent of whether
//! that CA exists and keeps a refusal from disclosing whether it does. An action that
//! addresses no CA of its own — creating one, listing the account's — is judged against
//! [`ANY_RESOURCE`], as IAM writes such a request.
//!
//! A statement's `Condition` applies only for the keys the request can answer, and those are
//! the keys a handler publishes: the ARN of the certificate template an issuance names
//! ([`TEMPLATE_ARN_KEY`]), beside the keys that name the calling principal. Every other key
//! is left unpublished, so a statement naming one stays undecided and the shared evaluator
//! reads it fail-closed.
//!
//! The decision here is the IDENTITY-based one. The policy a private CA carries is a document
//! of a different kind: "a policy grants access on a private CA to an Amazon Web Services
//! customer account, to Amazon Web Services Organizations, or to an Amazon Web Services
//! Organizations unit" (`PutPolicy` docs) — the cross-account share RAM also writes — so it
//! grants to principals of ANOTHER account rather than bounding the owning account's own
//! callers, and it neither grants nor refuses the requests this gate judges.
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

use crate::scaffolded::AccessDeniedException;

/// The resource an action that is not resource-scoped is judged against, as IAM writes it
/// for such a request.
pub const ANY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// This service's IAM action prefix: an action is `acm-pca:<OperationName>` ("Actions defined
/// by AWS Private Certificate Authority", IAM Service Authorization Reference), which is this
/// service's `arnNamespace` (`smithy_query(query="service_info")`) — the same string
/// [`crate::state::ARN_SERVICE`] spells into every ARN this service builds.
pub const ACTION_PREFIX: &str = crate::state::ARN_SERVICE;

/// The condition key an issuance answers with the certificate template it named: the
/// service-specific key AWS Private Certificate Authority publishes for `IssueCertificate`,
/// whose value is the request's `TemplateArn`.
pub const TEMPLATE_ARN_KEY: &str = "acm-pca:TemplateArn";

/// The global condition keys that name the PRINCIPAL a request was signed by, which this gate
/// answers exactly: the ARN of the principal that made the request, and the account that
/// principal belongs to (IAM's global condition keys).
const PRINCIPAL_ARN_KEY: &str = "aws:PrincipalArn";
const PRINCIPAL_ACCOUNT_KEY: &str = "aws:PrincipalAccount";

/// The global condition key naming the Region a decision is taken in ("aws:RequestedRegion —
/// the Region that was called in the request", IAM's global condition keys). A decision a
/// handler takes about ANOTHER Region's resource answers it with THAT Region, which is what
/// lets a statement scoped to one Region decide such a call.
pub const REQUESTED_REGION_KEY: &str = "aws:RequestedRegion";

/// The action a replica of a multi-Region CA is checked against on the PRIMARY CA: "you must
/// have the acm-pca:CreateCertificateAuthorityReplica permission on the primary CA […] Amazon
/// Web Services Private CA checks acm-pca:CreateCertificateAuthorityReplica once for each
/// replica" (`BatchCreateCertificateAuthorityReplica` docs) — so a batch is judged against it
/// rather than against the name of the operation that asked for the replicas.
pub const CREATE_REPLICA_ACTION: &str = "CreateCertificateAuthorityReplica";

/// The action each replica takes in ITS OWN Region: "and the acm-pca:CreateCertificateAuthority
/// permission in each replica Region" (same docs), a replica being a private CA of that Region
/// ("counts against the CA quota of its Region").
pub const CREATE_CERTIFICATE_AUTHORITY_ACTION: &str = "CreateCertificateAuthority";

/// The action a TAGGED replica additionally takes in its own Region: "If you tag the replicas,
/// you must also have the acm-pca:TagCertificateAuthority permission in each replica Region."
/// (same docs.)
pub const TAG_CERTIFICATE_AUTHORITY_ACTION: &str = "TagCertificateAuthority";

/// The resource a decision about a private CA THAT DOES NOT EXIST YET is taken against: every
/// private CA of this account in `region`, written as an ARN of this service with `*` under its
/// resource type ([`crate::state::CERTIFICATE_AUTHORITY_RESOURCE`]).
///
/// A request that creates a CA names no CA to be judged against, yet the tags it carries are
/// written onto the CA it is about to mint, so the tag decision addresses a resource rather
/// than [`ANY_RESOURCE`]: the one whose name is not known yet. IAM writes such a resource as
/// the wildcard over the type, which is also what a policy scoped to the account's private CAs
/// matches, so a grant written that way decides a tag-on-create.
#[must_use]
pub fn any_certificate_authority(region: &str) -> String {
    ::emulator_server::emulator_arn(
        crate::state::ARN_SERVICE,
        region,
        &format!("{}/*", crate::state::CERTIFICATE_AUTHORITY_RESOURCE),
    )
}

/// Authorize the TAGS a create carries, beside the decision about the create itself.
///
/// Tagging a resource while creating it is a tag write of its own, so it takes the tagging
/// action as well as the action that creates: "If you tag the replicas, you must also have the
/// acm-pca:TagCertificateAuthority permission"
/// (`BatchCreateCertificateAuthorityReplica` docs) states it for the replica path, and it is
/// the same rule for every create of this service that accepts tags. `tagged` says whether the
/// request carries any tag at all — a request without them asks for no tag write and takes no
/// tag decision — and `region` is the Region the CA would live in, which is what names the
/// resource the decision is taken against ([`any_certificate_authority`]).
///
/// Called BESIDE the create's own decision and before anything is read or written, so a caller
/// without the tag grant is refused and no resource is left behind.
pub fn authorize_tags_on_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    tagged: bool,
) -> Result<(), AccessDeniedException> {
    if !tagged {
        return Ok(());
    }
    authorize(
        engine,
        ctx,
        TAG_CERTIFICATE_AUTHORITY_ACTION,
        &any_certificate_authority(region),
    )
}

/// Authorize this request, where `action_name` is the action AWS documents the call as being
/// checked against — the operation's own name wherever its documentation names no other
/// ([`smithy_server_runtime::Operation::NAME`]) — and `resource` the ARN the request NAMES
/// (or [`ANY_RESOURCE`] for an action that addresses no CA of its own).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise, which each operation returns through
/// [`crate::scaffolded::Scaffolded::AccessDenied`]. Call it FIRST in a handler, before the
/// store is read or written and before the request's own values are judged, so a refused call
/// performs nothing and tells an unauthorized caller nothing about what the request named.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation of this service may take
/// this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action_name: &str,
    resource: &str,
) -> Result<(), AccessDeniedException> {
    authorize_with(engine, ctx, action_name, resource, Vec::new())
}

/// [`authorize`] for a request that publishes condition keys of its own: `published` are the
/// `(key, value)` pairs its members populate — [`TEMPLATE_ARN_KEY`] for an issuance — which
/// the statements' `Condition` blocks are decided against beside the keys naming the caller.
pub fn authorize_with<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action_name: &str,
    resource: &str,
    published: Vec<(String, String)>,
) -> Result<(), AccessDeniedException> {
    let action = format!("{ACTION_PREFIX}:{action_name}");
    let caller = caller(engine, ctx);
    let refusal = |reason: &str| {
        AccessDeniedException::new(iam::not_authorized_by_identity_policy(
            &caller.arn,
            &action,
            resource,
            reason,
        ))
    };
    // Every key the decision may read: the ones the request's own members populate, and the
    // ones that name the principal it was signed by. A credential that speaks for nobody
    // populates neither of the latter.
    let mut context = published;
    if !caller.principals.is_empty() {
        context.push((PRINCIPAL_ARN_KEY.to_string(), caller.arn.clone()));
        if let Some(parsed) = ::service_common::arn::parse(&caller.arn) {
            if !parsed.account.is_empty() {
                context.push((PRINCIPAL_ACCOUNT_KEY.to_string(), parsed.account.to_string()));
            }
        }
    }
    // The keys the request DECLARES it models, which is what gives IAM's empty-set reading
    // something to decide: every key it carries a value for.
    let published: Vec<&str> = context.iter().map(|(key, _)| key.as_str()).collect();
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision rests on the action, the resource and the conditions.
    let request = iam::Request::new(&action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(&published);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // Taken before any grant is read, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(refusal(&iam::no_identity_policy_allows(&action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(refusal(&reason));
    }
    Ok(())
}

/// One replica a request asks for, as this gate judges it.
#[derive(Debug, Clone)]
pub struct ReplicaGrant {
    /// The Region the replica would live in, which is the Region its own decisions are taken
    /// in ([`REQUESTED_REGION_KEY`]).
    pub region: String,
    /// Whether the entry carries tags for the replica, which is what makes
    /// [`TAG_CERTIFICATE_AUTHORITY_ACTION`] one of its decisions.
    pub tagged: bool,
}

/// Authorize the replicas of the multi-Region CA `primary_arn` names that `replicas` asks for.
///
/// The decisions are the ones Amazon Web Services Private CA documents for creating a replica,
/// rather than one decision about the name of the operation that asked:
/// [`CREATE_REPLICA_ACTION`] on the primary CA, once for each replica, and in each replica's
/// own Region [`CREATE_CERTIFICATE_AUTHORITY_ACTION`] and — for an entry that carries tags —
/// [`TAG_CERTIFICATE_AUTHORITY_ACTION`] on the ARN that replica would answer to
/// ([`crate::state::replica_arn`]). "If any replica is denied, the whole request is denied and
/// Amazon Web Services Private CA creates no replicas"
/// (`BatchCreateCertificateAuthorityReplica` docs), so the FIRST refusal is the answer and the
/// caller is told nothing further about what it asked for.
///
/// Each decision answers [`REQUESTED_REGION_KEY`] with the Region it is taken in: a replica is
/// created "in its Region with your credentials" (`CreateCertificateAuthorityReplica` docs),
/// while the decision about the primary belongs to the Region the request was made to, which
/// is the primary's own ("call this operation in the Region of the primary CA").
pub fn authorize_replicas<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    primary_arn: &str,
    replicas: &[ReplicaGrant],
) -> Result<(), AccessDeniedException> {
    let request_region = crate::state::request_region(&ctx.parts().headers);
    for replica in replicas {
        authorize_with(
            engine,
            ctx,
            CREATE_REPLICA_ACTION,
            primary_arn,
            in_region(&request_region),
        )?;
        // Creating a private CA addresses no CA of its own yet, so it is judged against the
        // resource IAM writes for such a request, as this service's own
        // `CreateCertificateAuthority` is.
        authorize_with(
            engine,
            ctx,
            CREATE_CERTIFICATE_AUTHORITY_ACTION,
            ANY_RESOURCE,
            in_region(&replica.region),
        )?;
        if replica.tagged {
            // Tagging addresses the CA whose tags are written, which is the replica: the
            // primary's ARN restated in the replica's Region. An ARN that names no private CA
            // of this service has no such restatement, and the decision is taken against the
            // ARN the request named, exactly as every other decision of this gate is — that
            // ARN is also one the handler refuses immediately afterwards
            // ([`crate::state::parse_certificate_authority_arn`]), so no tag is ever written
            // under it.
            let resource = crate::state::replica_arn(primary_arn, &replica.region)
                .unwrap_or_else(|| primary_arn.to_string());
            authorize_with(
                engine,
                ctx,
                TAG_CERTIFICATE_AUTHORITY_ACTION,
                &resource,
                in_region(&replica.region),
            )?;
        }
    }
    Ok(())
}

/// The condition context of a decision taken in `region`: the one key that names it.
fn in_region(region: &str) -> Vec<(String, String)> {
    vec![(REQUESTED_REGION_KEY.to_string(), region.to_string())]
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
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

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    ///
    /// `principal_policies` is where the collection rule itself lives — a role's or user's
    /// inline policies, the default version of each managed policy attached to it, and for a
    /// user the policies of the groups it belongs to — so this service reads an identity's
    /// permissions exactly as IAM's own authorizer does.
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

/// The principal this request speaks for, with the policies in force on it.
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
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no value of the request —
        // and in the assembled emulator the layer that authenticates a request refuses an
        // expired credential before any handler runs.
        Err(expired) => {
            let _ = expired;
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
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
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
    if let Some(role_name) =
        ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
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
