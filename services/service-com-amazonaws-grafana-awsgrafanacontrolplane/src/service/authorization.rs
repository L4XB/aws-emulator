// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step an operation runs BEFORE it reads or writes the workspace store.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the
//! request's own input, so a caller whose identity-based policies do not grant the action
//! is told it is not authorized rather than told anything about the resource it named, and
//! the call changes nothing. `AccessDeniedException` (HTTP 403) is a SERVICE-COMMON error
//! of this service's model (`smithy_query(query="digest")` lists it under
//! `common_errors`), so it is the answer every operation gives such a caller.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same place
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one
//!    the caller reads back for the credentials it signed with), else the IAM user that
//!    owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for
//!    that principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors (`principal_policies`, `permissions_boundary_document`),
//!    where the collection rule itself lives — so a policy `iam:PutRolePolicy` wrote takes
//!    effect on the next request, deleting it lifts it again, and this service reads an
//!    identity's permissions exactly as IAM's own authorizer does;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared
//!    evaluation of those documents against `(action, resource)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls
//!    to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings do. The
//! lookups stay in this service crate for the reason every other gate in this tree keeps
//! its own there: hoisting them into `service-common` would make every service that
//! depends on that crate link the IAM and STS service crates. WHICH IAM ENTITY a principal
//! ARN names carries no such dependency, so it is read through the shared
//! [`::service_common::iam_role`] rather than parsed again here.
//!
//! Amazon Managed Grafana publishes no resource-based policy of its own — the model
//! declares no policy operation and no policy member — so the decision here is the
//! identity-based one alone. The resource an operation is judged against is the ARN of the
//! workspace the request NAMES ([`crate::state::workspace_arn`]), or — for one that names no
//! single resource — of the COLLECTION the operation's own route addresses: the workspaces
//! collection ([`crate::state::workspaces_arn`]) for the operations bound beneath it, and the
//! version catalogue ([`crate::state::versions_arn`]) for the one that publishes it.
//!
//! ## The condition context
//!
//! A statement's `Condition` is part of its grant, so the decision is taken with the keys
//! this gate can answer for ([`PUBLISHED_CONDITION_KEYS`]): the global tag families a
//! request that PASSES tags answers for — `aws:RequestTag/<key>` carrying the value the
//! request sends under one tag key, and the multi-valued `aws:TagKeys` carrying every key it
//! names. Declaring them is what lets a tag-on-create guardrail be decided here exactly as
//! IAM decides it: a clause over a key the gate could not answer for would leave its
//! statement undecided, which never grants, so a request carrying NO tag has to be able to
//! answer that it carries none ([`authorize_with_tags`]).
//!
//! ## The decision a request can need BESIDES its own action
//!
//! Applying tags AT CREATION TIME performs this service's own tagging action on top of the
//! create, which AWS separates from the permission to create
//! ([`authorize_tag_on_create`]): a caller that may create a workspace but may not tag one
//! is refused and nothing is minted. It is decided by the same evaluation of the same
//! documents, so such a caller reads IAM's sentence about THAT action rather than about the
//! operation it called.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the IAM store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits.
//!   An explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for is refused. (A session the
//! authenticating layer has already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::AccessDeniedException;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// This service's IAM action prefix: an action is `grafana:<OperationName>` ("Actions
/// defined by Amazon Managed Grafana", IAM Service Authorization Reference), which is this
/// service's `arnNamespace` — the same string every workspace ARN it publishes spells.
pub const ACTION_PREFIX: &str = crate::state::GRAFANA_ARN_NAMESPACE;

/// The condition-key FAMILY one tag a request PASSES is named in, each member after the tag
/// key it carries: `aws:RequestTag/team` holds the value the request sends under the tag key
/// `team` ("`aws:RequestTag/tag-key` — compares the tag key-value pair that was passed in the
/// request", AWS General Reference, *Global condition context keys*).
const REQUEST_TAG_FAMILY: &str = "aws:RequestTag/";

/// The condition key carrying every tag KEY a request names, which is what a grant that
/// bounds WHICH tags may be passed is written over. Multi-valued, so a policy decides it
/// under one of IAM's set qualifiers.
const TAG_KEYS_KEY: &str = "aws:TagKeys";

/// The condition keys this gate can answer for, whether or not a request carries a value for
/// each: the global tag families, written up to and including the separator their members are
/// named after. A key outside that set leaves its statement undecided, which never grants and
/// never weakens a deny.
///
/// Every operation of this service answers for them, because every one of them knows the
/// tags it passes: the two that carry a `TagMap` pass the pairs the request named, and every
/// other operation passes none at all — which is an answer, not an absence.
const PUBLISHED_CONDITION_KEYS: &[&str] = &[REQUEST_TAG_FAMILY, TAG_KEYS_KEY];

/// The operation whose action TAGS a resource of this service: "Assigns one or more tags
/// (key-value pairs) to the specified resource" (`TagResource` doc), which is the action a
/// create carrying tags performs on top of its own.
pub const TAGGING_OPERATION: &str = "TagResource";

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `resource` the ARN of the resource the
/// request NAMES.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the modelled refusal otherwise, which each operation returns as its
/// own `AccessDeniedException`. Call it BEFORE the store is read or written, and with the
/// ARN built from what the request carried rather than from a stored record, so the
/// decision does not depend on whether that resource exists — which is also what keeps a
/// refused call from telling an unauthorized caller whether it does.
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
) -> Result<(), AccessDeniedException> {
    authorize_with_tags(engine, ctx, operation, resource, &[])
}

/// Authorize this request with the TAGS it passes published to the decision, for an
/// operation that carries a `TagMap`.
///
/// `tags` is the `(key, value)` pairs the REQUEST names, which fill the global tag families
/// this gate publishes ([`PUBLISHED_CONDITION_KEYS`]): one `aws:RequestTag/<key>` per pair
/// and one `aws:TagKeys` value per key, a multi-valued key being passed as one pair per
/// value, which is how [`::service_common::iam_authorization`] reads one. A request passing
/// no tag fills neither, and because the families are DECLARED that is read as "this request
/// carries no tag" rather than as "this emulator does not model the key" — so a grant scoped
/// to a tag the request does not pass refuses it, exactly as IAM refuses it.
pub fn authorize_with_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    tags: &[(String, String)],
) -> Result<(), AccessDeniedException> {
    let action = format!("{ACTION_PREFIX}:{operation}");
    let context = request_tag_context(tags);
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this service publishes no resource-based policy (see the module
    // docs), so the decision below rests on the action, the resource and the tags passed.
    let request = iam::Request::new(&action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            "with an explicit deny in an identity-based policy",
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            &format!("because no identity-based policy allows the {action} action"),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow
    // is not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => "with an explicit deny in a permissions boundary".to_string(),
            Decision::NotStated => {
                format!("because no permissions boundary allows the {action} action")
            }
        };
        return Err(not_authorized(&caller.arn, &action, resource, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with: who was refused, which action,
/// on which resource, and which of IAM's two rules refused it. Every value in it comes
/// from the request and from the stored policies — the principal from the credential the
/// request presented, the action from the operation it named, the resource from the ARN it
/// addressed.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: format!(
            "User: {principal} is not authorized to perform: {action} on resource: \
             {resource} {reason}"
        ),
    }
}

/// Authorize the TAGS a create applies at creation time.
///
/// Besides the create's own action, such a request performs this service's TAGGING action on
/// the resource the tags land on, so a caller that may create a workspace but may not tag one
/// is refused and nothing is minted. The decision is taken on the same
/// `(action, resource, condition context)` triple the separate `TagResource` call would be,
/// so a caller refused it reads IAM's sentence about the tagging action; recorded behaviour
/// puts that decision AHEAD of the create's own, so a request whose tags no grant of the
/// tagging action covers is told about that action rather than about the operation it
/// called.
///
/// A request carrying no tag performs no tagging action and is not judged for one.
///
/// For a CREATE the resource is the collection the create reaches, because the workspace
/// being created has no ARN yet: a grant of the tagging action scoped to the collection, or
/// to every resource, covers such a request, while one scoped to a particular workspace's ARN
/// does not — the one place this decision is narrower than AWS's, where the new resource's
/// own ARN is what the tagging action is evaluated against.
pub fn authorize_tag_on_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
    tags: &[(String, String)],
) -> Result<(), AccessDeniedException> {
    if tags.is_empty() {
        return Ok(());
    }
    authorize_with_tags(engine, ctx, TAGGING_OPERATION, resource, tags)
}

/// The condition context the tags a request PASSES determine: one `aws:RequestTag/<key>`
/// holding the value sent under that key, and one [`TAG_KEYS_KEY`] value per key named.
///
/// The pairs are built in sorted key order so one request determines one context whatever
/// order its `TagMap` iterated in.
fn request_tag_context(tags: &[(String, String)]) -> Vec<(String, String)> {
    let sorted: ::std::collections::BTreeMap<&str, &str> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let mut context = Vec::with_capacity(sorted.len() * 2);
    for (key, value) in sorted {
        context.push((format!("{REQUEST_TAG_FAMILY}{key}"), value.to_string()));
        context.push((TAG_KEYS_KEY.to_string(), key.to_string()));
    }
    context
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the
    /// IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// own accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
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
        // key id it presented is NOT quoted back — this module echoes no credential of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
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
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the
        // session ARN does not.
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

    /// The decision one stored document reaches about an action on a resource for a request
    /// that passes `tags` — the same context and published keys [`authorize_with_tags`]
    /// takes the decision under.
    fn decision_with_tags(
        document: &str,
        action: &str,
        resource: &str,
        tags: &[(&str, &str)],
    ) -> Decision {
        let passed: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let context = request_tag_context(&passed);
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[])
                .with_context(&context)
                .with_published_keys(PUBLISHED_CONDITION_KEYS),
        )
    }

    /// RULE: a grant narrowed by the global tag families is decided on the tags the REQUEST
    /// itself passes — so a request whose tags satisfy the clause is allowed, and one whose
    /// tags do not, including one that passes NO tag at all, is not.
    ///
    /// The rows span what the rule generalises over: which family the clause is written over
    /// (`aws:RequestTag/<key>`, the multi-valued `aws:TagKeys`, IAM's existence operator over
    /// one member of the family), how many tags the request passes (none, one, several), and
    /// whether the deciding pair is the one the clause names.
    #[test]
    fn a_grant_narrowed_by_the_request_tags_is_decided_on_the_tags_passed() {
        let by_value = r#"{"Statement":[{"Effect":"Allow","Action":"grafana:CreateWorkspace","Resource":"*","Condition":{"StringEquals":{"aws:RequestTag/team":"observability"}}}]}"#;
        let by_keys = r#"{"Statement":[{"Effect":"Allow","Action":"grafana:CreateWorkspace","Resource":"*","Condition":{"ForAllValues:StringEquals":{"aws:TagKeys":["team"]}}}]}"#;
        let by_absence = r#"{"Statement":[{"Effect":"Allow","Action":"grafana:CreateWorkspace","Resource":"*","Condition":{"Null":{"aws:RequestTag/team":"true"}}}]}"#;

        // (case, the document, the tags the request passes, the decision it reaches)
        type Row = (
            &'static str,
            &'static str,
            &'static [(&'static str, &'static str)],
            Decision,
        );
        let rows: &[Row] = &[
            (
                "the tag the clause names, with its value",
                by_value,
                &[("team", "observability")],
                Decision::Allowed,
            ),
            (
                "that tag beside another",
                by_value,
                &[("team", "observability"), ("owner", "ops")],
                Decision::Allowed,
            ),
            (
                "the tag the clause names, with another value",
                by_value,
                &[("team", "reporting")],
                Decision::NotStated,
            ),
            ("no tag at all", by_value, &[], Decision::NotStated),
            (
                "another tag entirely",
                by_value,
                &[("owner", "ops")],
                Decision::NotStated,
            ),
            (
                "only the key the clause admits",
                by_keys,
                &[("team", "observability")],
                Decision::Allowed,
            ),
            (
                "no key at all, which every key of the admitted set covers",
                by_keys,
                &[],
                Decision::Allowed,
            ),
            (
                "a key outside the admitted set",
                by_keys,
                &[("team", "obs"), ("owner", "ops")],
                Decision::NotStated,
            ),
            (
                "a clause asking for the key's absence, from an untagged request",
                by_absence,
                &[],
                Decision::Allowed,
            ),
            (
                "a clause asking for the key's absence, from a tagged request",
                by_absence,
                &[("team", "observability")],
                Decision::NotStated,
            ),
        ];

        for (case, document, tags, expected) in rows {
            let reached = decision_with_tags(document, "grafana:CreateWorkspace", "*", tags);
            assert_eq!(
                reached, *expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// RULE: the action this gate asks about is `grafana:<OperationName>`, so a policy
    /// scoped to this service's actions covers every operation of it and nothing outside
    /// it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"grafana:*","Resource":"*"}]}"#;
        for operation in [
            "CreateWorkspace",
            "DescribeWorkspace",
            "UpdateWorkspace",
            "DeleteWorkspace",
            "ListWorkspaces",
        ] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reached = decision(document, &action, "*");
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected grafana:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "s3:GetObject", "*");
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected grafana:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request
    /// addressed and which of IAM's rules refused — every part taken from the request and
    /// the stored policies.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = "arn:aws:sts::000000000000:assumed-role/grafana-admin/session-1";
        let region = "eu-west-1";
        // (case, the operation, the resource it addressed)
        let rows: &[(&str, &str, String)] = &[
            (
                "an action about the collection",
                "CreateWorkspace",
                crate::state::workspaces_arn(region),
            ),
            (
                "an action about one workspace",
                "DescribeWorkspace",
                crate::state::workspace_arn(region, "g-0123456789"),
            ),
            (
                "an action about the version catalogue",
                "ListVersions",
                crate::state::versions_arn(region),
            ),
        ];
        for (case, operation, resource) in rows {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reason = format!("because no identity-based policy allows the {action} action");
            let refusal = not_authorized(principal, &action, resource, &reason);
            assert_eq!(
                refusal.message,
                format!(
                    "User: {principal} is not authorized to perform: {action} on resource: \
                     {resource} {reason}"
                ),
                "case {case:?}: expected IAM's wording, got {:?}",
                refusal.message
            );
        }
    }
}
