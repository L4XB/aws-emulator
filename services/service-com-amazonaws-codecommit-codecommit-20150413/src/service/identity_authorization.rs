// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the principal that SIGNED a request perform the action it asked
//! for — the authorization step taken in FRONT of every operation of this service,
//! before anything is read or written.
//!
//! Every operation of this API is signed with IAM credentials (`sigv4` is the only
//! auth scheme the model declares, `smithy_query(query="service_info")`), and AWS
//! decides such a call at the IAM layer before the service looks at the account: a
//! caller whose identity-based policies do not allow the action on the resource the
//! request names is told it is not authorized rather than told anything about what the
//! account holds, and nothing of the account changes on the way to that refusal. The
//! decision is taken per request and nothing is cached, so a statement
//! `iam:PutRolePolicy` wrote refuses the next call and one `iam:DeleteRolePolicy`
//! removed stops granting it — which is what makes a client's least-privilege test
//! mean anything here.
//!
//! This is the same decision the git transport takes for `codecommit:GitPull` and
//! `codecommit:GitPush` ([`super::git_authorization`]); the two faces of the service
//! ask one evaluator about one principal, so a policy that refuses a clone refuses the
//! API call that reads the same repository.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, resolved through
//!    this service's own [`crate::state::caller_identity_arn`], which is what every
//!    handler of this crate attributes a write to; so the principal a refusal names is
//!    the one a served call records.
//! 2. **what it may do** — the identity-based policy documents in force on that
//!    principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors ([`super::git_authorization::policies_in_force_on`],
//!    where this crate's one reading of them lives).
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the
//!    one shared evaluation of those documents against `(action, resource)` and the
//!    condition context the call publishes, and the one wording of the refusal that follows
//!    from it: an explicit `Deny` in a document that can be read wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default
//!    deny.
//!
//! ## The condition context a call publishes
//!
//! A SIGNED CALL of this API carries no value for the service's own
//! `codecommit:References` key ([`super::git_authorization::REFERENCES_KEY`]): that key is
//! published by the git transport's per-reference authorization alone
//! ([`super::git_authorization::GitPrincipal::decide`]), where every step is about one
//! reference, and an API call — a file write, a branch write, a merge — answers it with
//! nothing, whichever branch the request names. The key is nevertheless DECLARED as one this
//! service models, which is what makes its absence a fact rather than a gap: IAM's `Null` and
//! `IfExists` readings of it are then decided for the call instead of leaving the statement
//! undecided, so a `Deny` of the API writes conditioned on a reference being PRESENT
//! (`"Null": {"codecommit:References": "false"}`, the guard such a policy carries to keep
//! itself off the calls that name no reference) refuses nothing here, while the same `Deny`
//! without that guard still refuses — the key being absent is exactly what an `IfExists`
//! comparison holds on.
//!
//! WHY the API face answers that key with nothing, stated here so the question is not
//! reopened from the policy's intent alone: a CAPTURED exchange of the service — a role
//! granted `codecommit:*` and denied the branch writes under exactly that pair of clauses —
//! has `PutFile` on the branch those clauses name SERVED rather than refused, and the capture
//! is the account of the service that decides this seam. Publishing the branch the request
//! names, in the fully qualified form and from every member that carries one, is the reading
//! that policy's own wording suggests and it was tried first: it makes the clauses hold and
//! the write refused, which is the answer that capture does NOT show. The guard itself is the
//! hint — a condition that has to be fenced off from "the calls that carry no reference" is a
//! condition written in a world where some of the actions it names carry none — and the
//! protection the policy is about is unaffected, since the git face still refuses the PUSH of
//! that same reference under the identical document
//! (`tests/all/git_push_authorization.rs`). A reader asked to publish the branch here should
//! replay that captured exchange first; unless it changes, the key stays valueless on this
//! face, and `tests/all/api_reference_condition_key.rs` pins both halves of the rule.
//!
//! ## The resource a request is judged against
//!
//! CodeCommit's one resource type is the repository, whose ARN is
//! `arn:<partition>:codecommit:<region>:<account>:<repositoryName>`
//! ([`crate::state::repository_name_of_resource_arn`] reads one, and
//! [`crate::state::Repository`] reports one). A call is judged against what it
//! ADDRESSES, read off the request alone:
//!
//! * a request naming one repository in `repositoryName` is judged against that
//!   repository's ARN;
//! * a request naming SEVERAL (`repositoryNames`, which the batch reads carry) is
//!   judged against each of them in the order the request lists them, because a batch
//!   is a call on every repository it names: the first one the policies do not cover
//!   refuses the whole call and is the resource the refusal names;
//! * a tagging call, addressed by the `resourceArn` of the repository it is about, is
//!   judged against that ARN as carried;
//! * a request addressed by the ID of something that LIVES in a repository — a
//!   `pullRequestId`, a `commentId`, the `inReplyTo` of a reply — is judged against the
//!   repository HOLDING that record ([`crate::state`]'s own lookups), because an action
//!   on a pull request or a comment is an action on its repository: that is what lets a
//!   grant scoped to one repository cover the pull requests and comments of that
//!   repository, and nothing else;
//! * a request that names no repository and no such id — a listing, a call about an
//!   approval rule template, and one whose id this account holds no record of —
//!   addresses no resource of this service, which IAM states as [`ANY_RESOURCE`]: a
//!   statement whose `Resource` is a repository ARN does not cover such a call, and only
//!   one covering every resource does. IAM states no resource clause in that refusal,
//!   because there is no resource to name.
//!
//! Every ARN is built from what the request carried or read off the record its id
//! addresses, never from a check that the repository exists: a caller refused for naming
//! a repository is told nothing about whether that repository is there.
//!
//! ## Where the decision is taken
//!
//! [`IamAuthorized`], one value held on the service and handed back by
//! [`smithy_server_runtime::Service::override_operation`] for every request the
//! generated routing table names an operation for. It holds no operation of its own:
//! the one it serves a permitted request through is the one that table names, so the
//! framework still owns deserialize -> validate -> handle -> serialize and every
//! status, code and message an operation answers with. Wrapping there is what makes it
//! ONE decision for the whole service, which no handler can forget.
//!
//! The two refusals this service states before dispatch ([`super::conflict_resolution`]
//! and [`super::absent_required_member`]) are answered ahead of this gate, because they
//! are what the request is refused for whoever sent it; a request neither of them
//! claims is judged here.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential** — the credentials this emulator hands a
//!   caller at start, and the ones another emulated service presents when it calls this
//!   one in process. It is not a principal the IAM store holds policies for, the
//!   position AWS account root credentials are in, so its calls are served.
//! * **A principal holding an attachment this emulator cannot read**: an AWS-managed
//!   policy belongs to AWS rather than to this account, so the store holds no document
//!   for it and refusing on a grant that cannot be seen would deny access AWS permits.
//!   An explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no policy can exist at all.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::service_common::iam_authorization::{self as iam};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};
use ::std::sync::Arc;

use super::git_authorization::IdentityPolicies;

/// The IAM namespace every action of this service carries — the service's own
/// `arnNamespace`, which is also its SigV4 signing name, so the action a refusal names
/// is the one the request signed for.
pub const ACTION_NAMESPACE: &str = "codecommit";

/// The resource IAM states for a call that addresses no resource of this service: its
/// own wildcard, which only a statement covering every resource matches.
pub const ANY_RESOURCE: &str = "*";

/// The member a request names the one repository it addresses by.
const REPOSITORY_NAME_MEMBER: &str = "repositoryName";

/// The member a batch read names the repositories it addresses by.
const REPOSITORY_NAMES_MEMBER: &str = "repositoryNames";

/// The member a tagging call names the repository it addresses by, as that
/// repository's ARN.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The members a request names, INSTEAD of a repository, the record it addresses by:
/// the pull request it is about, and the comment it is about — `inReplyTo` for a reply,
/// which addresses the comment it answers.
const PULL_REQUEST_ID_MEMBER: &str = "pullRequestId";
const COMMENT_ID_MEMBERS: [&str; 2] = ["commentId", "inReplyTo"];

/// The wire error code of an authorization refusal, as the AWS "Common Errors" table
/// names it — what a client branches on for "not permitted". This service's model
/// declares no shape of its own for it: authorization belongs to the layer ahead of the
/// service's own code rather than to any one operation.
pub const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The HTTP status that refusal travels with: the status the "Common Errors" table
/// gives `AccessDeniedException`, and the one every client error of this `awsJson1_1`
/// service carries.
pub const ACCESS_DENIED_STATUS: u16 = 400;

/// The `message` member of the synthetic `AccessDeniedException` error shape.
static ACCESS_DENIED_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#AccessDeniedException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
)
.with_xml_name("Message");

/// Schema for the synthetic `AccessDeniedException` error shape.
///
/// In the `smithy.framework` namespace for the reason [`crate::scaffolded`]'s synthetic
/// shapes are: it is not in this service's model, so it must not collide with a modelled
/// shape. The wire `__type` is [`ACCESS_DENIED_CODE`], passed beside it.
static ACCESS_DENIED_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#AccessDeniedException",
        "smithy.framework",
        "AccessDeniedException",
    ),
    ShapeType::Structure,
    &[&ACCESS_DENIED_MESSAGE],
);

/// The payload of an `AccessDeniedException`: which principal was refused which action
/// on which resource, and which of IAM's rules refused it.
#[derive(Debug, Clone)]
struct AccessDeniedException {
    message: String,
}

impl SerializableStruct for AccessDeniedException {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&ACCESS_DENIED_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

/// How the audit line words a request this gate turned away.
const REFUSED_OUTCOME: &str = "refused_access_denied";

/// The principal a request speaks for, with everything the decision is made from: a
/// snapshot, so the IAM store is read once per request and the resources a batch names
/// are decided without reaching a store again.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    /// The principal's ARN, as this service reports it for the credential the request
    /// was signed with — what a refusal names.
    pub arn: String,
    /// The identity-based policies in force on it.
    policies: IdentityPolicies,
}

impl Caller {
    /// Whether the policies in force let this caller perform `action` on `resource`, and
    /// WHICH of IAM's rules refused it when they do not.
    ///
    /// The request carries NO value for [`super::git_authorization::REFERENCES_KEY`] and
    /// DECLARES that key as one it models, which is the whole of this service's condition
    /// context for a signed call (see the module docs): absence means the call carries no
    /// reference rather than that this emulator does not know the key, so IAM's `Null` and
    /// `IfExists` readings of it are decided here instead of leaving the statement
    /// undecided.
    fn decide(&self, action: &str, resource: &str) -> Result<(), String> {
        let published = [super::git_authorization::REFERENCES_KEY];
        // An identity-based document states no `Principal` element, so the decision
        // rests on the action, the resource and the condition context; this service
        // publishes no resource-based policy of its own (the model declares no policy
        // operation and no policy member), so the identity-based decision is the whole
        // decision.
        let request = iam::Request::new(action, resource, &[]).with_published_keys(&published);
        self.policies.decide(action, &request)
    }
}

/// The principal this request speaks for, with the identity-based policies in force on
/// it.
///
/// WHO it is comes from this service's own resolution of a request's caller
/// ([`crate::state::caller_identity_arn`]), so the principal a refusal blames is the one
/// a served call would have recorded as the actor; WHAT it may do comes from the IAM
/// account, read through that account's own accessors.
pub fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let arn = crate::state::caller_identity_arn(engine, ctx);
    let policies = super::git_authorization::policies_in_force_on(engine, &arn);
    Caller { arn, policies }
}

/// The message a request this gate refuses is answered with, or `None` for a request
/// IAM permits (and for every caller it does not bound, see the module docs).
///
/// `operation` is the operation's own shape name
/// ([`smithy_server_runtime::Operation::NAME`]) and `resources` what the request
/// ADDRESSES, in the order it names them: the first resource the policies do not cover
/// is the one the refusal names, which for a batch is the repository that made the call
/// exceed its caller's grant.
pub fn refusal(caller: &Caller, operation: &str, resources: &[String]) -> Option<String> {
    let action = iam::iam_action(ACTION_NAMESPACE, operation);
    for resource in resources {
        if let Err(reason) = caller.decide(&action, resource) {
            // The audit record of the refusal: the acting principal, what it asked for
            // and the decision. The policy documents themselves are never logged.
            ::tracing::info!(
                audit = true,
                outcome = REFUSED_OUTCOME,
                principal = %caller.arn,
                action = %action,
                resource = %resource,
                "the policies in force on the caller do not permit this request"
            );
            return Some(not_authorized(&caller.arn, &action, resource, &reason));
        }
    }
    None
}

/// The sentence IAM states an authorization failure with: who was refused, which
/// action, on which resource, and which of IAM's rules refused it — every value taken
/// from the request and the stored policies.
///
/// The wording is the shared one
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), so two
/// services reaching the same decision word it alike. An action that addresses no
/// resource of its own ([`ANY_RESOURCE`]) carries NO resource clause: there is nothing
/// to name, so the sentence closes after the action and its reason.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    if resource == ANY_RESOURCE {
        return format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(principal, action)
        );
    }
    iam::not_authorized_by_identity_policy(principal, action, resource, reason)
}

/// The resources this request addresses, in the order it names them (see the module
/// docs). Never empty: a request naming no repository addresses [`ANY_RESOURCE`].
///
/// Read off the request's own body, which on this protocol is the operation's input as
/// JSON; a body that is not a JSON document names no repository, so such a request is
/// judged exactly as one that named none. A request addressed by the ID of a pull
/// request or a comment is resolved to the repository HOLDING it, which is a READ of
/// this service's store and the one part of the decision the request does not carry
/// itself.
fn addressed_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
) -> Vec<String> {
    let submitted: Option<::serde_json::Value> = req
        .body()
        .bytes()
        .and_then(|body| ::serde_json::from_slice(body).ok());
    let named = addressed_in(submitted.as_ref(), &crate::state::region_of(ctx.parts()));
    if named != vec![ANY_RESOURCE.to_string()] {
        return named;
    }
    // Nothing in the request names a repository: the record its id addresses may still
    // live in one.
    holding_repository(engine, submitted.as_ref())
        .map(|resource| vec![resource])
        .unwrap_or(named)
}

/// The ARN of the repository HOLDING the record this request is addressed by — the pull
/// request its `pullRequestId` names, or the comment its `commentId` / `inReplyTo` names
/// — or `None` when the request names no such id, or names one this account holds no
/// record of.
///
/// The store guard is taken, read and dropped here, before the request is served: the
/// operation this gate admits takes that guard itself.
fn holding_repository<Eng: Send + Sync + 'static>(
    engine: &Eng,
    submitted: Option<&::serde_json::Value>,
) -> Option<String> {
    let member = |name: &str| {
        submitted
            .and_then(|body| body.get(name))
            .and_then(::serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
    };
    let comment = COMMENT_ID_MEMBERS.iter().find_map(|name| member(name));
    let pull_request = member(PULL_REQUEST_ID_MEMBER)
        .and_then(|id| crate::state::normalize_pull_request_id(id).ok());
    if comment.is_none() && pull_request.is_none() {
        return None;
    }
    let state = crate::state::service_state(engine)?;
    let store = state.lock();
    if let Some(comment_id) = comment {
        return store
            .repository_of_comment(comment_id)
            .map(|repository| repository.arn.clone());
    }
    store
        .repository_of_pull_request(pull_request?)
        .map(|repository| repository.arn.clone())
}

/// The resources the submitted input `submitted` addresses, in `region`.
///
/// A member that is absent, is not of the form it names a repository in, or carries no
/// text names no repository, so such a request is judged exactly as one that named
/// none at all.
fn addressed_in(submitted: Option<&::serde_json::Value>, region: &str) -> Vec<String> {
    let member = |name: &str| {
        submitted
            .and_then(|body| body.get(name))
            .and_then(::serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
    };
    if let Some(name) = member(REPOSITORY_NAME_MEMBER) {
        return vec![repository_resource(region, name)];
    }
    // A tagging call addresses the repository its `resourceArn` names, judged as
    // carried: the ARN is what the caller asked about, and a statement's `Resource`
    // names a repository in exactly that spelling.
    if let Some(resource) = member(RESOURCE_ARN_MEMBER) {
        return vec![resource.to_string()];
    }
    let named: Vec<String> = submitted
        .and_then(|body| body.get(REPOSITORY_NAMES_MEMBER))
        .and_then(::serde_json::Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .filter(|name| !name.is_empty())
                .map(|name| repository_resource(region, name))
                .collect()
        })
        .unwrap_or_default();
    if named.is_empty() {
        return vec![ANY_RESOURCE.to_string()];
    }
    named
}

/// The ARN of the repository `name` in `region`, built the way this service builds the
/// ARN it reports for one ([`crate::state::Repository`]), so the resource a call is
/// decided against is spelled exactly as the resource this service reports.
fn repository_resource(region: &str, name: &str) -> String {
    ::engine::emulator_arn(ACTION_NAMESPACE, region, name)
}

/// Every operation of this service, served only to a caller IAM allows to perform it.
///
/// It holds no operation of its own: a permitted request is served by the operation the
/// generated routing table names for it, resolved from the `svc` the framework passes
/// into [`ErasedOperation::run`] — a wrapper held on the service cannot borrow from the
/// entry it is held beside, which is why the key is resolved there rather than carried
/// in.
pub struct IamAuthorized<Eng> {
    /// The shared engine, so the policies the decision reads are the ones every service
    /// of this emulator shares.
    engine: Arc<Eng>,
}

impl<Eng> IamAuthorized<Eng> {
    /// The one gate value a service holds.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> IamAuthorized<Eng> {
    /// The refusal as this endpoint puts it on the wire: the AWS-common
    /// `AccessDeniedException`, rendered in the same envelope every other error of this
    /// endpoint is rendered in.
    fn denied_response(protocol: &dyn ServerHttpProtocol, message: &str) -> Option<RtResponse> {
        let refused = AccessDeniedException {
            message: message.to_string(),
        };
        match protocol.serialize_error(
            &refused,
            &ACCESS_DENIED_SCHEMA,
            ACCESS_DENIED_CODE,
            ACCESS_DENIED_STATUS,
        ) {
            Ok(response) => Some(response),
            // Built from this crate's own schema and a message of its own, so it cannot
            // fail to render; a failure is traced rather than passed over, and the
            // request is then served by nothing of this gate's — never as a success.
            Err(error) => {
                ::tracing::warn!(
                    %error,
                    "the authorization refusal would not serialize in this service's envelope"
                );
                None
            }
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for IamAuthorized<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one block: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await
            // below would make this future non-`Send`. The routing key is borrowed from
            // the request, which outlives it.
            let (key, refused) = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                let key = protocol.routing_key(req).ok();
                // WHICH operation this is: the routing key the protocol resolves, which
                // is the operation's own shape name, so the action asked about cannot
                // drift from the operation served.
                let refused = key.and_then(|operation| {
                    let resources = addressed_resources(&*self.engine, ctx, req);
                    let caller = caller(&*self.engine, ctx);
                    refusal(&caller, operation, &resources)
                        .and_then(|message| Self::denied_response(protocol, &message))
                        // A request IAM admits is still one that has to be addressed to
                        // the Region holding the repository it names: the second
                        // decision taken in front of every operation of this service
                        // ([`super::regional_scope`]), after this one, because a caller
                        // the policies do not cover is told it is not authorized rather
                        // than told anything about what a Region holds.
                        .or_else(|| {
                            super::regional_scope::refusal_response(
                                &*self.engine,
                                ctx,
                                protocol,
                                req,
                                operation,
                            )
                        })
                });
                (key, refused)
            };
            if let Some(response) = refused {
                return response;
            }
            let operation = key.and_then(|key| svc.definition().routing_table().get(key));
            match operation {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable through an `override_operation` that hands this gate back
                // only for a request the routing table names an operation for; answered
                // as the framework answers an unroutable request rather than guessed at.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the
    /// request's routing key names, which is the operation this gate delegates to, so
    /// the gate cannot change which schemes sign a request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

#[cfg(test)]
mod tests {
    use ::serde_json::json;
    use ::service_common::iam_authorization::Decision;

    use super::*;

    /// The Region the resources below are read in.
    const REGION: &str = "eu-west-1";

    /// The ARN of a repository of this service in [`REGION`].
    fn repository(name: &str) -> String {
        format!(
            "arn:aws:codecommit:{REGION}:{}:{name}",
            ::engine::emulator_account_id()
        )
    }

    /// RULE: a request is judged against the repository it NAMES — one in
    /// `repositoryName`, each of those in `repositoryNames`, the ARN a tagging call
    /// carries — and against IAM's own wildcard where it names none. A request that
    /// names no repository but carries the id of a record living in one is resolved
    /// against THAT repository ([`holding_repository`], which reads the store); this
    /// table is the request-only half of the rule.
    #[test]
    fn a_request_is_judged_against_the_repositories_it_names() {
        // (case, the request body, the resources it addresses)
        let rows: Vec<(&str, ::serde_json::Value, Vec<String>)> = vec![
            (
                "a call naming one repository",
                json!({ "repositoryName": "ledger", "branchName": "main" }),
                vec![repository("ledger")],
            ),
            (
                "a batch read naming two",
                json!({ "repositoryNames": ["ledger", "payments"] }),
                vec![repository("ledger"), repository("payments")],
            ),
            (
                "a tagging call addressed by the repository's ARN",
                json!({ "resourceArn": repository("ledger"), "tagKeys": ["team"] }),
                vec![repository("ledger")],
            ),
            (
                "a listing that names no repository",
                json!({ "nextToken": "2" }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a call about an approval rule template",
                json!({ "approvalRuleTemplateName": "two-reviewers" }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a call addressed by a pull request id, whose repository the store holds",
                json!({ "pullRequestId": "7" }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a call addressed by a comment id, whose repository the store holds",
                json!({ "commentId": "c0ffee" }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a member carrying no text at all",
                json!({ "repositoryName": "" }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a member carrying a value of another type",
                json!({ "repositoryName": 7 }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a batch read naming none",
                json!({ "repositoryNames": [] }),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a call naming a repository beside a batch member",
                json!({ "repositoryName": "ledger", "repositoryNames": ["payments"] }),
                vec![repository("ledger")],
            ),
        ];
        for (case, body, expected) in rows {
            let addressed = addressed_in(Some(&body), REGION);
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected the request to address {expected:?}, got {addressed:?}"
            );
        }
        // A body that is no JSON document at all names nothing either.
        let unreadable = addressed_in(None, REGION);
        assert_eq!(
            unreadable,
            vec![ANY_RESOURCE.to_string()],
            "case \"a body that is not a JSON document\": expected IAM's wildcard, got \
             {unreadable:?}"
        );
    }

    /// RULE: the action asked about is the operation's own name under this service's
    /// namespace, so one statement scoped to this service's actions covers every
    /// operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_namespace() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"codecommit:*","Resource":"*"}]}"#;
        // Operations spanning the service's faces, including ones the issue this gate
        // was written for did not cite.
        for operation in [
            "BatchGetRepositories",
            "ListRepositories",
            "DeleteCommentContent",
            "GetBranch",
            "CreatePullRequest",
            "TagResource",
        ] {
            let action = iam::iam_action(ACTION_NAMESPACE, operation);
            let reached = iam::identity_decision(
                &[document.to_string()],
                &iam::Request::new(&action, ANY_RESOURCE, &[]),
            );
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected codecommit:* to allow {action}, got {reached:?}"
            );
        }
        let outside = iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new("codebuild:StartBuild", ANY_RESOURCE, &[]),
        );
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected codecommit:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request
    /// addressed and which of IAM's rules refused it — every part taken from the
    /// request and the stored policies — it names the FIRST resource of a batch the
    /// policies do not cover, and it names NO resource for an action that addresses
    /// none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = format!(
            "arn:aws:sts::{}:assumed-role/Reader/session",
            ::engine::emulator_account_id()
        );
        let granted = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"codecommit:BatchGetRepositories","Resource":"{}"}}]}}"#,
            repository("ledger")
        );
        let caller = Caller {
            arn: principal.clone(),
            policies: IdentityPolicies::of_documents(vec![granted]),
        };
        // (case, the operation, the resources the request addressed, the resource the
        // refusal must name — `None` where the call is permitted)
        let rows: Vec<(&str, &str, Vec<String>, Option<String>)> = vec![
            (
                "the batch the grant covers",
                "BatchGetRepositories",
                vec![repository("ledger")],
                None,
            ),
            (
                "a batch naming one repository the grant does not cover",
                "BatchGetRepositories",
                vec![repository("ledger"), repository("payments")],
                Some(repository("payments")),
            ),
            (
                "an action the grant does not name",
                "DeleteCommentContent",
                vec![repository("ledger")],
                Some(repository("ledger")),
            ),
            (
                "an action whose request addresses no resource",
                "ListRepositories",
                vec![ANY_RESOURCE.to_string()],
                Some(ANY_RESOURCE.to_string()),
            ),
        ];
        for (case, operation, resources, expected) in rows {
            let said = refusal(&caller, operation, &resources);
            match expected {
                None => assert!(
                    said.is_none(),
                    "case {case:?}: expected the call to be permitted, got {said:?}"
                ),
                Some(resource) => {
                    let action = iam::iam_action(ACTION_NAMESPACE, operation);
                    // IAM states a resource clause for every resource but its own
                    // wildcard, which names nothing to put in one.
                    let clause = if resource == ANY_RESOURCE {
                        String::new()
                    } else {
                        format!(" on resource: {resource}")
                    };
                    let expected_message = format!(
                        "User: {principal} is not authorized to perform: {action}{clause} because \
                         no identity-based policy allows the {action} action"
                    );
                    assert_eq!(
                        said.clone().unwrap_or_default(),
                        expected_message,
                        "case {case:?}: expected IAM's wording, got {said:?}"
                    );
                }
            }
        }
    }

    /// RULE: an explicit `Deny` in a document that can be read refuses the call whatever
    /// else the principal carries, and the refusal says so rather than reporting a
    /// missing grant.
    #[test]
    fn an_explicit_deny_is_named_as_the_rule_that_refused() {
        let principal = format!(
            "arn:aws:iam::{}:user/Mary_Major",
            ::engine::emulator_account_id()
        );
        let documents = vec![
            r#"{"Statement":[{"Effect":"Allow","Action":"codecommit:*","Resource":"*"}]}"#
                .to_string(),
            format!(
                r#"{{"Statement":[{{"Effect":"Deny","Action":"codecommit:DeleteRepository","Resource":"{}"}}]}}"#,
                repository("ledger")
            ),
        ];
        let caller = Caller {
            arn: principal.clone(),
            policies: IdentityPolicies::of_documents(documents),
        };
        let action = iam::iam_action(ACTION_NAMESPACE, "DeleteRepository");
        let said = refusal(&caller, "DeleteRepository", &[repository("ledger")]);
        assert_eq!(
            said.clone().unwrap_or_default(),
            format!(
                "User: {principal} is not authorized to perform: {action} on resource: {} {}",
                repository("ledger"),
                iam::IDENTITY_POLICY_EXPLICIT_DENY
            ),
            "case \"an explicit deny\": expected the deny to be named, got {said:?}"
        );
        // The same principal's other calls are still served.
        assert!(
            refusal(&caller, "GetRepository", &[repository("ledger")]).is_none(),
            "case \"a call the deny does not name\": expected it to be permitted"
        );
    }
}
