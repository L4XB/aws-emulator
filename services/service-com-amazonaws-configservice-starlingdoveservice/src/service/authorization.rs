// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken in front of every operation, before any handler reads or
//! writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a
//! handler would do, so a caller whose identity-based policies do not grant the action —
//! or that an explicit `Deny` covers — is told it is not authorized rather than told
//! anything about the resource it named, and the call performs nothing: a refused delete
//! leaves the resource behind, a refused write stores nothing, and a refused delivery
//! records nothing. The decision is a fact of the CREDENTIAL the request presented and
//! the policies in force on the principal it speaks for rather than of this service's
//! store, so it is taken once here rather than in each of this service's handlers.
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
//!    service's OWN accessors (`principal_policies`,
//!    `permissions_boundary_document`), where the collection rule itself lives — so a
//!    document `iam:PutRolePolicy` wrote takes effect on the next request and deleting it
//!    lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE
//!    evaluation of those documents against `(action, resource)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls
//!    to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the wording of a refusal
//! does.
//!
//! ## The action
//!
//! The action is `config:<OperationName>` — this service's `arnNamespace`, which is also
//! its `sigv4Name` (`smithy_query(query="service_info")`) — so one statement scoped to
//! this service's actions covers every operation of it and nothing outside it.
//!
//! A request that carries `Tags` asks for a SECOND action as well, `config:TagResource`:
//! tagging on create is a permission of its own, so a policy that grants the write alone
//! does not cover a write that also tags, and the call is refused with nothing created.
//! That holds for every operation of this model whose input declares a `Tags` member
//! rather than only for the one a recording covers — `TagResource` itself excepted, whose
//! own action already IS that permission.
//!
//! ## The resource
//!
//! The resource is the one the REQUEST addresses, read off the members this model binds a
//! resource identity to and only where the operation's own input schema DECLARES that
//! member (an `awsJson1_1` body may carry members the input shape does not declare, which
//! the codec discards, so reading one would judge a request against a resource the
//! operation never acts on):
//!
//! * the ARN a tag call names at `ResourceArn`;
//! * the Config rule a request names by `ConfigRuleName`, directly or inside the
//!   `ConfigRule` a write carries — judged against the ARN this account holds that rule
//!   under, because a rule's ARN carries an id Config assigned and no request carries it,
//!   so only the store can resolve the name a policy's `Resource` element was written
//!   against;
//! * the stored query a request names by `QueryName`, directly or inside the `StoredQuery`
//!   a write carries — judged against `stored-query/<QueryName>/*`, the query's ARN with
//!   the `*` any id matches in the resource-id segment, because the id is Config's and no
//!   request names one;
//! * [`ANY_RESOURCE`] — the resource IAM writes for a request that addresses no resource
//!   of its own — for everything else, `PutEvaluations` among them.
//!
//! A request judged against [`ANY_RESOURCE`] may still be ABOUT a resource of this service
//! (a rule name this account does not hold, a resource an operation addresses by a pair of
//! names), so for those requests the GRANT question is the weaker one `iam_authorization`
//! states for a gate that does not know the resource ARN: whether any readable `Allow`
//! covers the action at all. Refusing them on the resource element instead would deny
//! calls AWS permits. The DENY question is always decided against the resource, so a
//! `Deny` scoped to an ARN the request does address still refuses it.
//!
//! What a refusal NAMES as the resource is what Config reports for that operation, which
//! is not always the ARN the decision was made against: a rule is named by its
//! `ConfigRuleName` (the recorded refusal of a rule outside a policy's `Resource` names
//! the rule name), a stored query by the `stored-query/<QueryName>/*` ARN above, a tag
//! call by the ARN it named, and a request that addresses no resource names none — the
//! sentence closes after the action.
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
//!
//! Resolving the caller goes through STS's own `resolve_caller`, which first materialises
//! the session expiries the clock has already made due; that write is owed at the same
//! instant whether or not anybody called, which is why a REPORTING operation of this
//! service takes this decision too.

use std::time::SystemTime;

use ::aws_smithy_schema::Schema;
use ::serde_json::Value;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// This service's IAM action prefix: an action is `config:<OperationName>`, which is this
/// service's `arnNamespace` and `sigv4Name` alike (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "config";

/// The action a request carrying `Tags` needs BESIDE the operation's own, because tagging
/// is a permission of its own: `config:TagResource`. It is also the NAME of the operation
/// whose own action that already is, which is why that operation asks for it once.
const TAG_RESOURCE_ACTION: &str = "TagResource";

/// The resource IAM writes for a request that addresses no resource of this service, and
/// the segment an ARN carries where the request names no value for it.
const ANY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The member a request carries the tags a write would attach at, as this model declares
/// it on every tag-carrying input (`smithy_query(query="operation",
/// operation="PutStoredQuery")` gives `Tags`; `PutResourceConfig` declares the same name
/// over a map).
const TAGS_MEMBER: &str = "Tags";

/// The member a tag call names the resource it acts on at
/// (`smithy_query(query="operation", operation="TagResource")` gives `ResourceArn`).
const RESOURCE_ARN_MEMBER: &str = "ResourceArn";

/// The member a request names a Config rule at, and the structure a rule WRITE carries it
/// inside (`smithy_query(query="operation", operation="DeleteConfigRule")` gives
/// `ConfigRuleName`; `PutConfigRule` carries it at `ConfigRule.ConfigRuleName`).
const CONFIG_RULE_NAME_MEMBER: &str = "ConfigRuleName";
/// See [`CONFIG_RULE_NAME_MEMBER`].
const CONFIG_RULE_MEMBER: &str = "ConfigRule";

/// The member a request names a stored query at, and the structure a query WRITE carries it
/// inside (`smithy_query(query="operation", operation="GetStoredQuery")` gives `QueryName`;
/// `PutStoredQuery` carries it at `StoredQuery.QueryName`).
const QUERY_NAME_MEMBER: &str = "QueryName";
/// See [`QUERY_NAME_MEMBER`].
const STORED_QUERY_MEMBER: &str = "StoredQuery";

/// One refused request: who was refused, which action, the resource Config names for it
/// when the request addressed one, and which of IAM's rules withheld the grant.
#[derive(Debug, Clone)]
pub struct Denied {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    principal: String,
    /// The IAM action the request asked for.
    action: String,
    /// The resource Config names in the refusal, or `None` for a request that addresses
    /// none — where there is nothing to name.
    resource: Option<String>,
    /// Why the grant was withheld, as the refusal's closing clause words it.
    reason: String,
}

impl Denied {
    /// The refusal in IAM's own wording: the principal the credential speaks for, the
    /// action the request asked for, the resource it addressed when it addressed one, and
    /// which of IAM's rules refused. Every value in it comes from the request and from the
    /// stored policies; the sentence itself is `service_common`'s, so this service and
    /// every other one that reaches the same decision word it alike.
    #[must_use]
    pub fn message(&self) -> String {
        match &self.resource {
            Some(resource) => iam::not_authorized_by_identity_policy(
                &self.principal,
                &self.action,
                resource,
                &self.reason,
            ),
            None => format!(
                "{} {}",
                iam::not_authorized_to_perform_action(&self.principal, &self.action),
                self.reason
            ),
        }
    }
}

/// Whether IAM lets this request perform the action of `operation` — the operation's own
/// name ([`::smithy_server_runtime::Operation::NAME`]), which is the routing key the
/// request named — on the resource it addresses.
///
/// `input` is that operation's own input schema, which is what says WHICH members of the
/// body name a resource, and `body` the request's own bytes. A body that is not a readable
/// JSON object names no resource, which is decided as a request that addresses none.
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see
/// the module docs); `Err` carries the refusal this service answers as
/// `AccessDeniedException`. Taken BEFORE the operation runs, so a refused request reads
/// and writes nothing.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    input: &Schema,
    body: &[u8],
) -> Result<(), Denied> {
    let document = ::serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    let addressed = addressed_resource(engine, ctx, input, &document);
    let caller = caller(engine, ctx);
    // These two operations have no resource-level ARN in the Config service
    // authorization reference. Their wildcard resource is the actual target.
    let evaluation_region = matches!(
        operation,
        "StartResourceEvaluation" | "GetResourceEvaluationSummary"
    )
    .then(|| crate::state::request_region(ctx));
    let documents = iam::prepare_documents(&caller.documents);
    decide(
        &caller,
        &documents,
        &iam::iam_action(ACTION_PREFIX, operation),
        &addressed,
        evaluation_region.as_deref(),
    )?;
    // "To use tags, you must also have permission to use the tagging action": a write that
    // carries tags needs the tagging permission as well, so either one withheld refuses the
    // call and nothing is created. `TagResource` asks for it once — its own action is that
    // permission.
    if operation != TAG_RESOURCE_ACTION && carries_tags(&document, input) {
        decide(
            &caller,
            &documents,
            &iam::iam_action(ACTION_PREFIX, TAG_RESOURCE_ACTION),
            &addressed,
            None,
        )?;
    }
    Ok(())
}

/// One action's decision, under IAM's own evaluation order.
fn decide(
    caller: &Caller,
    documents: &[iam::PreparedDocument],
    action: &str,
    addressed: &Addressed,
    evaluation_region: Option<&str>,
) -> Result<(), Denied> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, so the decision below rests on the action and the resource.
    let request = iam::Request::new(action, &addressed.judged, &caller.principals);
    let context;
    let request = if let Some(region) = evaluation_region {
        context = [("aws:RequestedRegion".to_string(), region.to_string())];
        request
            .with_context(&context)
            .with_published_keys(&["aws:RequestedRegion"])
    } else {
        request
    };
    // Only allow the unknown-resource fallback when an ARN could be
    // missing. It cannot evaluate conditions, including RequestedRegion.
    let unresolved = |policies: &[iam::PreparedDocument]| {
        evaluation_region.is_none() && may_allow(policies, action, &addressed.judged)
    };
    let identity_said = iam::identity_decision_prepared(documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(caller.refused(
            action,
            addressed,
            iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
        ));
    }
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || unresolved(documents)
        || caller.identity_is_unbounded();
    if !granted {
        return Err(caller.refused(action, addressed, iam::no_identity_policy_allows(action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow is
    // not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let boundary = iam::prepare_documents(::std::slice::from_ref(boundary));
        let reason = match iam::identity_decision_prepared(&boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if unresolved(&boundary) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(action)
            }
        };
        return Err(caller.refused(action, addressed, reason));
    }
    Ok(())
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one whose input names no resource this gate can resolve to an ARN,
/// and which may still be about a resource a statement is scoped to (see the module docs).
///
/// A request that DOES address a resource is decided against that resource alone, where the
/// resource element is what AWS matches it on.
fn may_allow(documents: &[iam::PreparedDocument], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}

/// The resource a request addresses, as the decision and the refusal each need it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Addressed {
    /// The resource IAM judges the action against (see the module docs).
    judged: String,
    /// The resource Config NAMES in a refusal, or `None` for a request that addresses none.
    reported: Option<String>,
}

impl Addressed {
    /// A request that addresses no resource of this service.
    fn any() -> Self {
        Self {
            judged: ANY_RESOURCE.to_string(),
            reported: None,
        }
    }
}

/// [`Addressed`] for this request, with the Config rule it names resolved through this
/// service's OWN store — a rule's ARN carries an id Config assigned, so the name a request
/// carries is resolvable only there.
///
/// A READ of that store, taken and released before the operation runs: it changes nothing a
/// later caller sees.
fn addressed_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    input: &Schema,
    document: &Value,
) -> Addressed {
    let held = config_rule_name(document, input).and_then(|name| {
        let state = crate::state::service_state(engine)?;
        let store = state.lock();
        store.config_rules.get(name).map(|rule| rule.arn.clone())
    });
    addressed(
        document,
        input,
        &crate::state::request_region(ctx),
        held.as_deref(),
    )
}

/// The resource `document` addresses, where `held_rule_arn` is the ARN this account holds
/// the Config rule the request names under, when it names one this account holds.
///
/// Split from the store lookup above so the reading itself is decided by the request and
/// the model alone.
fn addressed(
    document: &Value,
    input: &Schema,
    region: &str,
    held_rule_arn: Option<&str>,
) -> Addressed {
    if let Some(arn) = member(document, input, RESOURCE_ARN_MEMBER) {
        return Addressed {
            judged: arn.to_string(),
            reported: Some(arn.to_string()),
        };
    }
    if let Some(name) = config_rule_name(document, input) {
        return Addressed {
            // A rule this account does not hold has no ARN to judge against: the request
            // falls to the weaker grant question rather than to a resource element nothing
            // could have been written against ([`may_allow`]).
            judged: held_rule_arn.unwrap_or(ANY_RESOURCE).to_string(),
            // Config names a rule by the name the request gave it.
            reported: Some(name.to_string()),
        };
    }
    if let Some(name) = stored_query_name(document, input) {
        let arn = crate::state::stored_query_arn(region, name, ANY_RESOURCE);
        return Addressed {
            judged: arn.clone(),
            reported: Some(arn),
        };
    }
    Addressed::any()
}

/// The `ConfigRuleName` this request names, directly or inside the `ConfigRule` a write
/// carries.
///
/// TRIMMED, the way every handler of this service keys a rule, so the name the decision
/// resolves and the one a handler acts on are one string.
fn config_rule_name<'a>(document: &'a Value, input: &Schema) -> Option<&'a str> {
    member(document, input, CONFIG_RULE_NAME_MEMBER)
        .or_else(|| {
            wrapped(
                document,
                input,
                CONFIG_RULE_MEMBER,
                &crate::ops::types::ConfigRule::SCHEMA,
                CONFIG_RULE_NAME_MEMBER,
            )
        })
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// The `QueryName` this request names, directly or inside the `StoredQuery` a write carries.
fn stored_query_name<'a>(document: &'a Value, input: &Schema) -> Option<&'a str> {
    member(document, input, QUERY_NAME_MEMBER).or_else(|| {
        wrapped(
            document,
            input,
            STORED_QUERY_MEMBER,
            &crate::ops::types::StoredQuery::SCHEMA,
            QUERY_NAME_MEMBER,
        )
    })
}

/// Whether this request asks for tags to be attached, which is what makes the tagging
/// permission part of what it needs.
///
/// `Tags` is a LIST on most of this model's tag-carrying inputs and a MAP on
/// `PutResourceConfig`, so both spellings are read; a body stating it in any other shape
/// carries no tag this gate can read, and an EMPTY one asks for no tag to be attached.
fn carries_tags(document: &Value, input: &Schema) -> bool {
    let Some(tags) = declared(input, TAGS_MEMBER).and_then(|_| document.get(TAGS_MEMBER)) else {
        return false;
    };
    match tags {
        Value::Array(tags) => !tags.is_empty(),
        Value::Object(tags) => !tags.is_empty(),
        _ => false,
    }
}

/// The non-empty string this request carries at the member `name` of its own input, or
/// `None` when the input does not DECLARE that member or the body states no string there.
fn member<'a>(document: &'a Value, input: &Schema, name: &str) -> Option<&'a str> {
    let declared = declared(input, name)?;
    document
        .get(declared)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// The same for a member the input carries INSIDE the structure `wrapper` — a rule or query
/// WRITE takes the shape itself rather than its members — where `shape` is that structure's
/// own schema, which is what declares the member's name.
fn wrapped<'a>(
    document: &'a Value,
    input: &Schema,
    wrapper: &str,
    shape: &Schema,
    name: &str,
) -> Option<&'a str> {
    let wrapper = declared(input, wrapper)?;
    let name = declared(shape, name)?;
    document
        .get(wrapper)?
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// The name `schema` declares the member `name` under, or `None` for a shape that declares
/// no such member — which is what keeps a body member the operation's input does not
/// declare, and which the codec therefore discards, out of the decision.
fn declared<'a>(schema: &'a Schema, name: &str) -> Option<&'a str> {
    schema
        .members()
        .iter()
        .copied()
        .find_map(|declared| declared.member_name().filter(|member| *member == name))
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

    /// This caller's refusal of one action on the resource the request addressed.
    fn refused(&self, action: &str, addressed: &Addressed, reason: String) -> Denied {
        Denied {
            principal: self.arn.clone(),
            action: action.to_string(),
            resource: addressed.reported.clone(),
            reason,
        }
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
    use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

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
        Err(_expired) => {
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
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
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

    #[test]
    fn evaluation_endpoints_honor_region_on_both_policy_layers() {
        let regional = r#"{"Statement":[{"Effect":"Allow","Action":"config:*","Resource":"*","Condition":{"StringEquals":{"aws:RequestedRegion":"eu-west-1"}}}]}"#;
        let global = r#"{"Statement":[{"Effect":"Allow","Action":"config:*","Resource":"*"}]}"#;
        let restricted = r#"{"Statement":[{"Effect":"Allow","Action":"config:*","Resource":"arn:aws:config:us-west-2:000000000000:config-rule/example"}]}"#;
        for (policy, boundary, eu, us) in [
            (regional, None, true, false),
            (global, Some(regional), true, false),
            (restricted, None, false, false),
            (global, None, true, true),
        ] {
            let caller = Caller {
                arn: "arn:aws:iam::000000000000:role/regional".to_string(),
                principals: Vec::new(),
                documents: vec![policy.to_string()],
                boundary: boundary.map(str::to_string),
                account_credential: false,
                unreadable_attachment: false,
            };
            let documents = iam::prepare_documents(&caller.documents);
            for action in [
                "config:StartResourceEvaluation",
                "config:GetResourceEvaluationSummary",
            ] {
                for (region, allowed) in [("eu-west-1", eu), ("us-west-2", us)] {
                    let result =
                        decide(&caller, &documents, action, &Addressed::any(), Some(region));
                    assert_eq!(
                        result.is_ok(),
                        allowed,
                        "{action} at {region} with {policy}"
                    );
                }
            }
        }
    }

    /// The Region a row's request is signed for; its value is never asserted on, only
    /// carried into the ARN a stored-query row is judged against.
    const REGION: &str = "us-west-2";

    /// An ARN this account holds a Config rule under, the way Config mints one: an id it
    /// assigned rather than the rule's name.
    fn held_rule_arn() -> String {
        crate::state::config_rule_arn(REGION, "config-rule-0123456789ab")
    }

    /// RULE: the resource a request is judged against is the resource its input NAMES at a
    /// member the model declares — the ARN a tag call carries, the stored ARN of the Config
    /// rule it names, the `stored-query/<name>/*` ARN of the stored query it names — and
    /// the any-resource wildcard for a request that names none, including one carrying such
    /// a member the operation's input does not declare.
    #[test]
    fn the_judged_resource_is_the_resource_the_input_names() {
        let rule = held_rule_arn();
        let query = crate::state::stored_query_arn(REGION, "saved-query", ANY_RESOURCE);
        let tagged = crate::state::config_rule_arn(REGION, "config-rule-ba9876543210");
        // (case, the operation's input schema, the body, the resource it is judged against,
        //  the resource a refusal names)
        let rows: Vec<(&str, &Schema, Value, String, Option<String>)> = vec![
            (
                "a delete naming a rule this account holds",
                crate::ops::types::DELETE_CONFIG_RULE_INPUT_SCHEMA,
                ::serde_json::json!({ "ConfigRuleName": "retention" }),
                rule.clone(),
                Some("retention".to_string()),
            ),
            (
                "a write carrying the rule inside the shape",
                crate::ops::types::PUT_CONFIG_RULE_INPUT_SCHEMA,
                ::serde_json::json!({ "ConfigRule": { "ConfigRuleName": "retention" } }),
                rule.clone(),
                Some("retention".to_string()),
            ),
            (
                "a tag call naming an ARN",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                ::serde_json::json!({ "ResourceArn": tagged, "Tags": [] }),
                tagged.clone(),
                Some(tagged.clone()),
            ),
            (
                "a stored-query read naming a query",
                crate::ops::types::GET_STORED_QUERY_INPUT_SCHEMA,
                ::serde_json::json!({ "QueryName": "saved-query" }),
                query.clone(),
                Some(query.clone()),
            ),
            (
                "a stored-query write carrying the query inside the shape",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                ::serde_json::json!({ "StoredQuery": { "QueryName": "saved-query" } }),
                query.clone(),
                Some(query.clone()),
            ),
            (
                "an evaluation delivery, which addresses no resource of its own",
                crate::ops::types::PUT_EVALUATIONS_INPUT_SCHEMA,
                ::serde_json::json!({ "ResultToken": "token", "TestMode": true }),
                ANY_RESOURCE.to_string(),
                None,
            ),
            (
                "a member the operation's input does not declare",
                crate::ops::types::PUT_EVALUATIONS_INPUT_SCHEMA,
                ::serde_json::json!({ "ResultToken": "token", "ConfigRuleName": "retention" }),
                ANY_RESOURCE.to_string(),
                None,
            ),
            (
                "a body that is not an object",
                crate::ops::types::DELETE_CONFIG_RULE_INPUT_SCHEMA,
                ::serde_json::json!([]),
                ANY_RESOURCE.to_string(),
                None,
            ),
        ];
        for (case, input, body, judged, reported) in rows {
            let actual = addressed(&body, input, REGION, Some(&rule));
            assert_eq!(
                actual,
                Addressed {
                    judged: judged.clone(),
                    reported: reported.clone()
                },
                "case {case:?}: expected the resource {judged:?} (reported as {reported:?}), \
                 got {actual:?}"
            );
        }
    }

    /// RULE: a Config rule this account does NOT hold has no ARN to judge against, so such
    /// a request is judged against the any-resource wildcard while the refusal still names
    /// the rule the request asked about.
    #[test]
    fn a_rule_this_account_does_not_hold_is_judged_against_any_resource() {
        let actual = addressed(
            &::serde_json::json!({ "ConfigRuleName": "absent" }),
            crate::ops::types::DELETE_CONFIG_RULE_INPUT_SCHEMA,
            REGION,
            None,
        );
        assert_eq!(
            actual,
            Addressed {
                judged: ANY_RESOURCE.to_string(),
                reported: Some("absent".to_string()),
            },
            "case \"a rule nobody created\": expected the any-resource wildcard named as the \
             rule, got {actual:?}"
        );
    }

    /// RULE: a request asks for the tagging permission as well exactly when it carries tags
    /// at a `Tags` member its own input declares — whichever shape the model gives that
    /// member — and an empty one asks for no tag to be attached.
    #[test]
    fn a_tag_carrying_request_also_needs_the_tagging_permission() {
        // (case, the operation's input schema, the body, whether tagging is also needed)
        let rows: Vec<(&str, &Schema, Value, bool)> = vec![
            (
                "a write carrying a tag list",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                ::serde_json::json!({
                    "StoredQuery": { "QueryName": "saved-query" },
                    "Tags": [{ "Key": "team", "Value": "beta" }],
                }),
                true,
            ),
            (
                "a write carrying an empty tag list",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                ::serde_json::json!({
                    "StoredQuery": { "QueryName": "saved-query" },
                    "Tags": [],
                }),
                false,
            ),
            (
                "a write carrying no tags at all",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                ::serde_json::json!({ "StoredQuery": { "QueryName": "saved-query" } }),
                false,
            ),
            (
                "a write carrying a tag map",
                crate::ops::types::PUT_RESOURCE_CONFIG_INPUT_SCHEMA,
                ::serde_json::json!({ "Tags": { "team": "beta" } }),
                true,
            ),
            (
                "a tag member the operation's input does not declare",
                crate::ops::types::PUT_EVALUATIONS_INPUT_SCHEMA,
                ::serde_json::json!({
                    "ResultToken": "token",
                    "Tags": [{ "Key": "team", "Value": "beta" }],
                }),
                false,
            ),
        ];
        for (case, input, body, expected) in rows {
            let actual = carries_tags(&body, input);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the tagging permission to be needed == {expected}, \
                 got {actual}"
            );
        }
    }

    /// RULE: the refusal names the principal, the action, the resource Config reports for
    /// the request when it addressed one and which of IAM's rules refused — every part
    /// taken from the request and the stored policies — and it names no resource for a
    /// request that addresses none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let caller = Caller {
            arn: format!(
                "arn:aws:sts::{}:assumed-role/config-reader/session-1",
                ::engine::emulator_account_id()
            ),
            principals: Vec::new(),
            documents: Vec::new(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        };
        // (case, the resource the request addressed, the clause the sentence carries)
        let rows: Vec<(&str, Addressed, String)> = vec![
            (
                "an operation that addresses no resource",
                Addressed::any(),
                String::new(),
            ),
            (
                "a delete of a rule outside the policy's resources",
                Addressed {
                    judged: held_rule_arn(),
                    reported: Some("retention".to_string()),
                },
                " on resource: retention".to_string(),
            ),
            (
                "a tagged write of a stored query",
                Addressed {
                    judged: crate::state::stored_query_arn(REGION, "saved-query", ANY_RESOURCE),
                    reported: Some(crate::state::stored_query_arn(
                        REGION,
                        "saved-query",
                        ANY_RESOURCE,
                    )),
                },
                format!(
                    " on resource: {}",
                    crate::state::stored_query_arn(REGION, "saved-query", ANY_RESOURCE)
                ),
            ),
        ];
        for (case, addressed, clause) in rows {
            for action in ["DeleteConfigRule", TAG_RESOURCE_ACTION] {
                let action = iam::iam_action(ACTION_PREFIX, action);
                for reason in [
                    iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
                    iam::no_identity_policy_allows(&action),
                ] {
                    let message = caller
                        .refused(&action, &addressed, reason.clone())
                        .message();
                    assert_eq!(
                        message,
                        format!(
                            "User: {} is not authorized to perform: {action}{clause} {reason}",
                            caller.arn
                        ),
                        "case {case:?}: expected IAM's wording, got {message:?}"
                    );
                }
            }
        }
    }
}
