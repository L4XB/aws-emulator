// SPDX-License-Identifier: CC0-1.0

//! The POLICY ENGINE a gateway carries: the authorization decision every `tools/call` on
//! its MCP surface is taken under, and what a call the policies deny is answered with.
//!
//! # What decides a call
//!
//! "A policy engine is a collection of policies that evaluates and authorizes agent tool
//! calls. When associated with a gateway, the policy engine intercepts all agent requests
//! and determines whether to allow or deny each action based on the defined policies"
//! (`smithy_query query=doc shape=GatewayPolicyEngineConfiguration`). A gateway names one in
//! `policyEngineConfiguration`, and the `mode` says whether its decision is enforced:
//! `ENFORCE` "enforces decisions by allowing or denying agent operations", where `LOG_ONLY`
//! "does not enforce the decision" (`smithy_query query=shape
//! shape=GatewayPolicyEngineConfiguration`). A policy carries the same distinction of its own
//! in `enforcementMode`, so a `LOG_ONLY` policy decides nothing about the call either.
//!
//! # The decision
//!
//! The policies are Cedar or Dogwood statements (`smithy_query query=doc
//! shape=GatewayPolicyEngineConfiguration member=arn`), and the decision is the one those
//! languages take: an explicit `forbid` that holds denies the call whatever permits it, a
//! call no `permit` applies to is denied by default, and only a call some `permit` applies
//! to and no `forbid` denies is allowed. A statement's scope says what it decides about —
//! the PRINCIPAL is the IAM identity the call was signed by, named by its ARN, the ACTION is
//! the tool as the gateway publishes it (`<targetName>___<toolName>`) and the RESOURCE is the
//! gateway itself — and its `when guardrails` block, where it carries one, says what the
//! content of the call has to be for it to hold.
//!
//! The identity a call presents is the one its credential speaks for: for a call signed by an
//! assumed-role session, the ROLE it was assumed from — named either as IAM holds the role or as
//! the assumed-role ARN the sessions of it extend — and not the session, which is the credential
//! the call was made with rather than the identity behind it. So a statement naming that role
//! covers every session of it, whatever session name it was opened under, while one naming a
//! single session names an identity no call presents and therefore covers none. A statement
//! whose principal position covers nothing is a statement that does not apply to the call, so a
//! caller a `permit` does not name falls to the default deny.
//!
//! A `suppressOutput` statement decides the OTHER half: it is evaluated once the tool has
//! run, over the output it produced, and a statement that holds withholds that output from
//! the caller.
//!
//! # Fail closed
//!
//! A guardrail condition this emulator cannot evaluate — a screened data path the request
//! does not carry, a check or a category the built-in provider does not assess
//! ([`super::guardrail_assessment`]), a statement in a form this reader cannot read — denies
//! the call. An authorization that could not be taken is not an authorization, so the call
//! is refused rather than served on an evaluation nothing performed.

use std::time::SystemTime;

use serde_json::Value;

use crate::state;

use super::guardrail_assessment::confidence_score;

/// The JSON-RPC error code a call the gateway's policies denied is answered under, and the
/// sentence that error carries around the reason the decision was taken for.
pub(super) const TOOL_EXECUTION_DENIED: i64 = -32002;

/// The status a call whose OUTPUT a policy withholds is answered under: the caller is not
/// allowed the result, which is a refusal of the request and not of the credential.
pub(super) const OUTPUT_WITHHELD_STATUS: u16 = 403;

/// The message a denied call is answered with, around the reason the decision was taken for.
pub(super) fn tool_execution_denied(reason: &str) -> String {
    format!("Tool Execution Denied: Tool call not allowed due to policy enforcement [{reason}]")
}

/// The reason a call an explicit statement decided against is denied for: the policy that
/// decided it.
fn policy_evaluation_denied(policy_id: &str) -> String {
    format!("Policy evaluation denied due to {policy_id}")
}

/// The reason a call no policy applies to is denied for.
const NO_POLICY_APPLIES: &str = "No policy applies to the request (denied by default).";

/// The reason a call whose screened data path resolves nothing is denied for: the path, as
/// the policy that screens it writes it.
fn missing_screened_field(path: &str) -> String {
    format!(
        "Authorization denied: request missing field(s) required for guardrail evaluation: \
         {path}."
    )
}

/// The enforcement mode a gateway's policy engine takes decisions under
/// (`GatewayPolicyEngineMode`).
const MODE_ENFORCE: &str = "ENFORCE";

/// The enforcement mode a POLICY is itself enforced under (`EnforcementMode`).
const POLICY_ENFORCEMENT_ACTIVE: &str = "ACTIVE";

/// The entity type a statement's ACTION position names a tool by.
const ACTION_ENTITY_TYPE: &str = "AgentCore::Action::";

/// The entity type a statement's RESOURCE position names a gateway by, which is the one
/// entity type a policy of this plane decides about
/// ([`crate::state::POLICY_RESOURCE_ENTITY_TYPE`]).
const RESOURCE_ENTITY_TYPE: &str = "AgentCore::Gateway::";

/// The entity type a statement's PRINCIPAL position names an IAM identity by, which is the
/// type a position restricted to the identity type as a whole names.
///
/// An identity is named by its ARN inside it, which is the value a position constrained to one
/// identity is decided on ([`named_identity`]).
const PRINCIPAL_ENTITY_TYPE: &str = "AgentCore::IamEntity";

/// The longest statement text this reader reads: the model's own ceiling on one
/// (`Statement` is 1..10000 characters, `smithy_query query=shape shape=Statement`), in
/// bytes, so a text past what the model admits is never walked.
const MAX_STATEMENT_BYTES: usize = 10_000;

/// How deeply nested a statement's brackets may be before this reader stops reading it.
///
/// A policy of this plane nests a handful deep (a condition inside a block, a list inside a
/// call), so this is far above anything a statement writes and bounds what a caller's own
/// text can make the reader walk.
const MAX_NESTING: usize = 32;

/// The id an entity reference names, or `None` for a reference of another entity type: the
/// reference renders as `<Type>::"<id>"`, which is how both languages write one.
fn entity_id(reference: &str, entity_type: &str) -> Option<String> {
    reference
        .strip_prefix(entity_type)
        .and_then(unquote)
        .map(str::to_string)
}

/// The policy engine ATTACHED to a gateway, as the surface serving it reads it: the
/// statements that decide its calls, owned, so no store lock is held while a call is served.
#[derive(Debug, Default)]
pub(super) struct AttachedPolicyEngine {
    /// Whether the engine's decision is enforced at all (`mode`).
    enforced: bool,
    /// Every statement of every policy of the engine, in the engine's own policy order.
    statements: Vec<Statement>,
}

/// The policy engine `gateway` names, with the policies it holds at `now`, or `None` for a
/// gateway that names none and for one whose engine this account no longer holds.
pub(super) fn attached(
    store: &state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState,
    gateway: &state::GatewayRecord,
    now: SystemTime,
) -> Option<AttachedPolicyEngine> {
    let configuration = gateway.policy_engine_configuration.as_ref()?;
    let engine = store
        .policy_engines
        .values()
        .find(|engine| engine.policy_engine_arn == configuration.arn)?;
    let mut statements = Vec::new();
    for (policy_id, policy) in &engine.policies {
        // A policy decides a call only once it is in force: one still being created, being
        // deleted or running in `LOG_ONLY` decides nothing about this call.
        if policy.status_at(now) != state::POLICY_STATUS_ACTIVE
            || policy.enforcement_mode != POLICY_ENFORCEMENT_ACTIVE
        {
            continue;
        }
        statements.extend(Statement::read_definition(policy_id, &policy.definition));
    }
    Some(AttachedPolicyEngine {
        enforced: configuration.mode == MODE_ENFORCE,
        statements,
    })
}

/// The call a gateway's policy engine decides: the tool as the gateway publishes it, who is
/// calling it, and the arguments the call carries.
#[derive(Debug)]
pub(super) struct CalledTool<'c> {
    /// `<targetName>___<toolName>`, which is what a statement's action position names.
    pub(super) name: &'c str,
    /// The IAM identity whose credential signed the call, as this service resolves a caller
    /// everywhere else ([`crate::service::authorization::request_principal`]), which is what a
    /// statement's principal position is decided against.
    pub(super) principal: &'c str,
    /// The call's own `arguments` object, which a screened data path resolves against.
    pub(super) arguments: Value,
}

impl<'c> CalledTool<'c> {
    /// The call a `tools/call`'s `params` makes: the tool it names and the arguments it
    /// carries, read exactly as the dispatch reads them, so the decision is taken about the
    /// call that would be served, as made by `principal`.
    pub(super) fn of(params: Option<&'c Value>, principal: &'c str) -> Self {
        Self {
            principal,
            name: params
                .and_then(|params| params.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
            arguments: params
                .and_then(|params| params.get("arguments"))
                .filter(|arguments| arguments.is_object())
                .cloned()
                .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
        }
    }
}

/// The document a tool's result carries, as a `context.output` reference reads it: the one
/// text item of the result, parsed as the JSON the target answered with.
///
/// A result whose text is not a JSON object carries no member to screen, which is a document
/// with nothing in it rather than a document this reader invents.
pub(super) fn produced_document(result: &Value) -> Value {
    result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str)
        .and_then(|text| ::serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(::serde_json::Map::new()))
}

impl AttachedPolicyEngine {
    /// Why this engine denies `called`, or `None` when it allows the call to reach its
    /// target.
    pub(super) fn refuses_call(&self, gateway_arn: &str, called: &CalledTool<'_>) -> Option<String> {
        if !self.enforced {
            return None;
        }
        let mut permitted = false;
        let mut forbidden = None;
        let mut unevaluated = false;
        for statement in self
            .statements
            .iter()
            .filter(|statement| statement.decides_the_call())
            .filter(|statement| statement.applies_to(gateway_arn, called))
        {
            match statement.holds(&called.arguments, None) {
                Held::Yes if statement.effect == Effect::Forbid => {
                    forbidden.get_or_insert_with(|| statement.policy_id.clone());
                }
                Held::Yes => permitted = true,
                Held::No => {}
                // A path the request does not carry is the one reason a denial states of
                // its own, so it is answered before any other.
                Held::MissingField(path) => return Some(missing_screened_field(&path)),
                Held::Unevaluated => unevaluated = true,
            }
        }
        match (forbidden, permitted && !unevaluated) {
            (Some(policy_id), _) => Some(policy_evaluation_denied(&policy_id)),
            (None, true) => None,
            (None, false) => Some(NO_POLICY_APPLIES.to_string()),
        }
    }

    /// Whether deciding `called` CALLS a check of the built-in guardrail provider: some
    /// statement in force that applies to the call holds under a guardrails block naming one
    /// of its checks.
    ///
    /// The decision itself is not taken here — what this answers is whether taking it runs a
    /// guardrail check at all, which is work the gateway's own role has to be allowed to
    /// perform before it is performed ([`super::guardrail_authorization`]). Every statement
    /// that applies is asked, whichever half of the decision it takes: a statement over the
    /// OUTPUT is evaluated by the same check once the tool has run, so a call whose
    /// evaluation cannot be authorized is refused before the tool runs rather than after.
    ///
    /// An engine whose decision is not enforced evaluates nothing, so it calls no check.
    pub(super) fn calls_a_guardrail_check(
        &self,
        gateway_arn: &str,
        called: &CalledTool<'_>,
    ) -> bool {
        self.enforced
            && self
                .statements
                .iter()
                .filter(|statement| statement.applies_to(gateway_arn, called))
                .any(Statement::calls_a_guardrail_check)
    }

    /// The message a call whose OUTPUT a policy withholds is answered with: that the output
    /// was blocked, and the decision it was blocked by.
    fn output_blocked(policy_id: &str) -> String {
        format!(
            "Output blocked by policy: {}",
            policy_evaluation_denied(policy_id)
        )
    }

    /// Why this engine withholds the output `produced` by the tool `called` ran, or `None`
    /// when the caller is served the result.
    pub(super) fn withholds_output(
        &self,
        gateway_arn: &str,
        called: &CalledTool<'_>,
        produced: &Value,
    ) -> Option<String> {
        if !self.enforced {
            return None;
        }
        for statement in self
            .statements
            .iter()
            .filter(|statement| statement.effect == Effect::SuppressOutput)
            .filter(|statement| statement.applies_to(gateway_arn, called))
        {
            match statement.holds(&called.arguments, Some(produced)) {
                Held::Yes | Held::MissingField(_) | Held::Unevaluated => {
                    return Some(Self::output_blocked(&statement.policy_id))
                }
                Held::No => {}
            }
        }
        None
    }
}

/// What one statement decides, and about what.
#[derive(Debug)]
struct Statement {
    /// The policy the statement came from, which a denial it decides names.
    policy_id: String,
    effect: Effect,
    /// The IAM identity the statement's principal position names, by ARN, or `None` where that
    /// position constrains nothing.
    principal: Option<String>,
    /// The tool the statement's action position names, or `None` where that position
    /// constrains nothing.
    action: Option<String>,
    /// The gateway the statement's resource position names, or `None` where that position
    /// constrains nothing.
    resource: Option<String>,
    /// The guardrails block the statement holds under, where it carries one.
    condition: Option<GuardrailCondition>,
    /// Whether the statement is in a form this reader could not read, in which case nothing
    /// it decides can be established and the call is denied.
    unreadable: bool,
}

/// What a statement does with the call it applies to.
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    Permit,
    Forbid,
    /// Withholds the output of the tool that ran.
    SuppressOutput,
}

impl Effect {
    /// The keyword a statement of this effect opens with, which is how a refusal names the
    /// effect the statement carries.
    fn stated(&self) -> &'static str {
        match self {
            Self::Permit => "permit",
            Self::Forbid => "forbid",
            Self::SuppressOutput => "suppressOutput",
        }
    }
}

/// Whether a statement's condition held for the call.
#[derive(Debug)]
enum Held {
    Yes,
    No,
    /// A screened data path the request does not carry, named as the policy writes it.
    MissingField(String),
    /// The condition could not be evaluated at all.
    Unevaluated,
}

impl Statement {
    /// Every statement one policy's definition carries, under that policy's id.
    ///
    /// The two languages a definition may carry are read by their own readers: a CEDAR
    /// statement by the Cedar language's own implementation (`cedar_policy`, the parser
    /// this crate already reads a statement's scope with), and a DOGWOOD statement by the
    /// reader below, because Dogwood is this service's own language — it carries effects and
    /// `when guardrails` conditions Cedar has no grammar for
    /// (`smithy_query query=doc shape=PolicyDefinition member=policy`) and no crate
    /// implements it. A definition that carries no statement at all (a generated asset)
    /// decides nothing.
    fn read_definition(
        policy_id: &str,
        definition: &crate::ops::types::PolicyDefinition,
    ) -> Vec<Self> {
        match definition {
            crate::ops::types::PolicyDefinition::Cedar(cedar) => {
                Self::read_cedar(policy_id, &cedar.statement)
            }
            crate::ops::types::PolicyDefinition::Policy(statement) => {
                Self::read_all(policy_id, &statement.statement)
            }
            crate::ops::types::PolicyDefinition::policyGeneration(_) => Vec::new(),
        }
    }

    /// Every statement a CEDAR policy text carries, read off the PARSED form by the Cedar
    /// language's own implementation, so the positions are those of the language rather than
    /// of a reading of the text.
    ///
    /// A Cedar statement carries conditions over entity attributes, which this surface
    /// resolves no entities for: a statement carrying one is unreadable here, so the call
    /// under it is denied rather than served on a condition nothing evaluated. A text the
    /// language's own parser rejects is unreadable for the same reason.
    fn read_cedar(policy_id: &str, text: &str) -> Vec<Self> {
        use std::str::FromStr as _;

        if text.len() > MAX_STATEMENT_BYTES {
            return vec![Self::unreadable(policy_id)];
        }
        let Ok(parsed) = ::cedar_policy::PolicySet::from_str(text) else {
            return vec![Self::unreadable(policy_id)];
        };
        parsed
            .policies()
            .map(|policy| {
                Self::of_cedar(policy_id, policy).unwrap_or_else(|| Self::unreadable(policy_id))
            })
            .collect()
    }

    /// One statement off a PARSED Cedar policy, or `None` for one this surface cannot
    /// decide: a condition over entity attributes it resolves no entities for, a principal
    /// position naming an entity it resolves no identity for, or a scope naming an entity of
    /// another type.
    fn of_cedar(policy_id: &str, policy: &::cedar_policy::Policy) -> Option<Self> {
        // A rendering this reader could not obtain says nothing about whether the statement
        // carries a condition, so it is a statement it cannot read rather than one with no
        // condition.
        let Ok(rendered) = policy.to_json() else {
            return None;
        };
        let conditional = rendered["conditions"]
            .as_array()
            .is_some_and(|conditions| !conditions.is_empty());
        if conditional {
            return None;
        }
        let principal = match policy.principal_constraint() {
            ::cedar_policy::PrincipalConstraint::Any => None,
            // `==` names the identity itself and `in` names one it belongs to; either way the
            // position is decided on the identity the reference names.
            ::cedar_policy::PrincipalConstraint::Eq(named)
            | ::cedar_policy::PrincipalConstraint::In(named) => Some(identity_named_by(&named)?),
            // A position restricted to the identity TYPE covers every identity of it, which is
            // every caller this surface resolves one for.
            ::cedar_policy::PrincipalConstraint::Is(entity_type)
                if entity_type.to_string() == PRINCIPAL_ENTITY_TYPE =>
            {
                None
            }
            _ => return None,
        };
        let action = match policy.action_constraint() {
            ::cedar_policy::ActionConstraint::Any => None,
            ::cedar_policy::ActionConstraint::Eq(action) => {
                Some(entity_id(&action.to_string(), ACTION_ENTITY_TYPE)?)
            }
            _ => return None,
        };
        let resource = match policy.resource_constraint() {
            // A position restricted to the gateway TYPE covers every gateway of it, which
            // is the constraint this plane's own write guard requires
            // (`crate::state::policy_definition_defect`); one restricted to any OTHER type
            // names no gateway, so it is a position this reader cannot decide.
            ::cedar_policy::ResourceConstraint::Any => None,
            ::cedar_policy::ResourceConstraint::Is(entity_type)
                if entity_type.to_string() == RESOURCE_ENTITY_TYPE.trim_end_matches("::") =>
            {
                None
            }
            ::cedar_policy::ResourceConstraint::Eq(resource) => {
                Some(entity_id(&resource.to_string(), RESOURCE_ENTITY_TYPE)?)
            }
            _ => return None,
        };
        Some(Self {
            policy_id: policy_id.to_string(),
            effect: match policy.effect() {
                ::cedar_policy::Effect::Permit => Effect::Permit,
                ::cedar_policy::Effect::Forbid => Effect::Forbid,
            },
            principal,
            action,
            resource,
            condition: None,
            unreadable: false,
        })
    }

    /// A statement in a form this reader could not read: it covers every call and holds for
    /// none of them, so the call under it is denied.
    fn unreadable(policy_id: &str) -> Self {
        Self {
            policy_id: policy_id.to_string(),
            effect: Effect::Forbid,
            principal: None,
            action: None,
            resource: None,
            condition: None,
            unreadable: true,
        }
    }

    /// Every statement the DOGWOOD text of one policy carries, under that policy's id.
    ///
    /// A policy's statement text may carry more than one statement, each ended by `;`, so
    /// each is read on its own; a fragment this reader cannot read is kept as an unreadable
    /// statement rather than dropped, because a statement nobody can read decides nothing
    /// and the call under it is denied.
    ///
    /// The text is BOUNDED before it is read: the model's own `Statement` length constraint
    /// (1..10000 characters, `smithy_query query=shape shape=Statement`) is the ceiling a
    /// statement reaches this reader under, and a text past it is not read at all. The
    /// reading itself walks the text once per statement and never recurses, so no depth of
    /// nesting a caller writes can grow the stack ([`MAX_NESTING`] is where it stops
    /// reading).
    fn read_all(policy_id: &str, text: &str) -> Vec<Self> {
        if text.len() > MAX_STATEMENT_BYTES {
            return vec![Self::unreadable(policy_id)];
        }
        let text = strip_comments(text);
        split_top_level(&text, ';')
            .into_iter()
            .filter(|fragment| !fragment.trim().is_empty())
            .map(|fragment| Self::read(policy_id, &fragment))
            .collect()
    }

    /// One statement, read from its text.
    fn read(policy_id: &str, text: &str) -> Self {
        let unreadable = Self::unreadable(policy_id);
        let text = strip_annotations(text.trim());
        let Some((head, rest)) = text.split_once('(') else {
            return unreadable;
        };
        let effect = match head.trim() {
            "permit" => Effect::Permit,
            "forbid" => Effect::Forbid,
            "suppressOutput" => Effect::SuppressOutput,
            _ => return unreadable,
        };
        let Some((scope, tail)) = split_at_close(rest, '(', ')') else {
            return unreadable;
        };
        let mut principal = None;
        let mut action = None;
        let mut resource = None;
        for position in split_top_level(&scope, ',') {
            match read_position(position.trim()) {
                Some(Position::Unconstrained) => {}
                Some(Position::Principal(named)) => principal = Some(named),
                Some(Position::Action(named)) => action = Some(named),
                Some(Position::Resource(named)) => resource = Some(named),
                None => return unreadable,
            }
        }
        let tail = tail.trim();
        let condition = if tail.is_empty() {
            None
        } else {
            match read_guardrails(tail) {
                Some(condition) => Some(condition),
                None => return unreadable,
            }
        };
        Self {
            policy_id: policy_id.to_string(),
            effect,
            principal,
            action,
            resource,
            condition,
            unreadable: false,
        }
    }

    /// Whether this statement decides whether the CALL is allowed, as opposed to what is
    /// done with the output of a tool that ran.
    fn decides_the_call(&self) -> bool {
        matches!(self.effect, Effect::Permit | Effect::Forbid)
    }

    /// Whether this statement holds under a guardrails block that calls a check of the
    /// BUILT-IN guardrail provider, which is a check the policy engine has to invoke to decide
    /// whether the statement holds at all.
    fn calls_a_guardrail_check(&self) -> bool {
        self.condition
            .as_ref()
            .is_some_and(GuardrailCondition::calls_the_built_in_provider)
    }

    /// Whether this statement's scope covers `called` on the gateway `gateway_arn`.
    ///
    /// A position the statement leaves unconstrained covers every value there is, which is
    /// what a bare `principal`, `action` or `resource` means in both languages; a statement
    /// this reader could not read covers the call, so that what it might have decided is never
    /// passed over.
    fn applies_to(&self, gateway_arn: &str, called: &CalledTool<'_>) -> bool {
        if self.unreadable {
            return true;
        }
        self.principal
            .as_ref()
            .is_none_or(|named| principal_covers(named, called.principal))
            && self.action.as_ref().is_none_or(|named| named == called.name)
            && self
                .resource
                .as_ref()
                .is_none_or(|named| named == gateway_arn)
    }

    /// Whether this statement holds for a call carrying `arguments`, and for the output
    /// `produced` where the tool has already run.
    fn holds(&self, arguments: &Value, produced: Option<&Value>) -> Held {
        if self.unreadable {
            return Held::Unevaluated;
        }
        match &self.condition {
            None => Held::Yes,
            Some(condition) => condition.holds(arguments, produced),
        }
    }
}

/// What one position of a statement's scope constrains.
enum Position {
    Unconstrained,
    Principal(String),
    Action(String),
    Resource(String),
}

/// What `position` of a scope constrains, or `None` for a constraint this reader cannot
/// read — an entity it resolves no identity for, a set it cannot enumerate.
fn read_position(position: &str) -> Option<Position> {
    let (variable, constraint) = match position.find(char::is_whitespace) {
        Some(at) => (&position[..at], position[at..].trim()),
        None => (position, ""),
    };
    match variable {
        // A principal position constrains WHO calls, which is the identity the call was
        // signed by.
        "principal" => read_principal_constraint(constraint).map(|named| match named {
            Some(named) => Position::Principal(named),
            None => Position::Unconstrained,
        }),
        "action" => read_constraint(constraint, ACTION_ENTITY_TYPE).map(|named| match named {
            Some(named) => Position::Action(named),
            None => Position::Unconstrained,
        }),
        "resource" => read_constraint(constraint, RESOURCE_ENTITY_TYPE).map(|named| match named {
            Some(named) => Position::Resource(named),
            None => Position::Unconstrained,
        }),
        _ => None,
    }
}

/// The entity one position names: `Some(Some(id))` for a position constrained to one entity
/// of `entity_type`, `Some(None)` for one constrained to nothing or to that type as a whole,
/// and `None` for a constraint this reader cannot read.
fn read_constraint(constraint: &str, entity_type: &str) -> Option<Option<String>> {
    if constraint.is_empty() {
        return Some(None);
    }
    // `is <Type>` restricts the position to a type rather than to one entity of it, which
    // covers every entity of that type.
    if let Some(named) = constraint.strip_prefix("is ") {
        return named
            .trim()
            .trim_end_matches("::")
            .eq(entity_type.trim_end_matches("::"))
            .then_some(None);
    }
    let named = constraint.strip_prefix("==")?.trim();
    let identifier = named.strip_prefix(entity_type)?.trim();
    Some(Some(unquote(identifier)?.to_string()))
}

/// The IAM identity one PRINCIPAL position names: `Some(Some(arn))` for a position
/// constrained to one identity, `Some(None)` for one constrained to nothing or to the identity
/// type as a whole, and `None` for a constraint this reader cannot read.
fn read_principal_constraint(constraint: &str) -> Option<Option<String>> {
    if constraint.is_empty() {
        return Some(None);
    }
    // `is <Type>` restricts the position to a type rather than to one entity of it, which
    // covers every identity of that type.
    if let Some(named) = constraint.strip_prefix("is ") {
        return named
            .trim()
            .trim_end_matches("::")
            .eq(PRINCIPAL_ENTITY_TYPE)
            .then_some(None);
    }
    // `==` names the identity itself and `in` names one it belongs to; either way the position
    // is decided on the identity the reference names.
    let named = constraint
        .strip_prefix("==")
        .or_else(|| constraint.strip_prefix("in "))?;
    Some(Some(named_identity(named.trim())?.to_string()))
}

/// The IAM identity the entity reference `reference` of a principal position names: the ARN
/// inside `<PRINCIPAL_ENTITY_TYPE>::"<arn>"`, kept only where it is one that names an identity.
///
/// The entity TYPE is required, exactly as the action and resource positions require theirs
/// ([`read_constraint`]): a reference of another type names no IAM identity, so the statement
/// stays unreadable and denies the call rather than being decided on a reference this surface
/// resolves nothing for. The ARN is read off the FIRST `::"` after it, because an identity ARN
/// carries `::` of its own inside the quotes.
fn named_identity(reference: &str) -> Option<&str> {
    let typed = reference.trim().strip_prefix(PRINCIPAL_ENTITY_TYPE)?;
    let (empty, quoted) = typed.split_once("::\"")?;
    empty.is_empty().then_some(())?;
    let named = quoted.trim_end().strip_suffix('"')?;
    names_an_identity(named).then_some(named)
}

/// The IAM identity the entity `uid` of a parsed CEDAR principal position names, read off the
/// parsed type and id rather than off the rendered reference.
fn identity_named_by(uid: &::cedar_policy::EntityUid) -> Option<String> {
    if uid.type_name().to_string() != PRINCIPAL_ENTITY_TYPE {
        return None;
    }
    let named = <::cedar_policy::EntityId as AsRef<str>>::as_ref(uid.id());
    names_an_identity(named).then(|| named.to_string())
}

/// Whether `named` is an ARN that names an IAM identity at all: a role or a user of this
/// account, or a session assumed from one of its roles. Read through the tree's own readings of
/// each form, so a statement is read exactly where it names an identity — whether or not that
/// identity is one a call ever presents ([`principal_covers`]).
fn names_an_identity(named: &str) -> bool {
    named_role(named).is_some()
        || ::service_common::iam_role::user_name(named).is_some()
        || ::service_common::iam_role::assumed_role_session_role_name(named).is_some()
}

/// The ROLE `named` names, where it names a role rather than one session of one: IAM's own
/// `arn:<partition>:iam::<account>:role<path><name>`, and the
/// `arn:<partition>:sts::<account>:assumed-role/<role name>` that every session ARN of that
/// role extends with its own session name.
///
/// Both name the same role: one as IAM holds it, the other in the namespace the sessions of it
/// are named in — which is the form a statement about a role, whichever session it is acting
/// under, is written in.
fn named_role(named: &str) -> Option<&str> {
    ::service_common::iam_role::role_name(named).or_else(|| assumed_role_without_a_session(named))
}

/// The role name the STS assumed-role ARN `named` carries, when it names the role and NO
/// session of it (`arn:<partition>:sts::<account>:assumed-role/<role name>`).
///
/// Read under the conditions the session form is read under
/// ([`::service_common::iam_role::assumed_role_session_role_name`]): an STS identity ARN is
/// partition-global, and one naming another account names no identity of this one. A value
/// carrying a further segment is a SESSION of the role rather than the role itself, which that
/// reading answers for, so the two never answer for the same value.
fn assumed_role_without_a_session(named: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse_of(named, "sts")?;
    if !arn.region.is_empty() {
        return None;
    }
    if !arn.account.is_empty() && arn.account != ::emulator_server::emulator_account_id() {
        return None;
    }
    let role = arn
        .resource
        .strip_prefix(ASSUMED_ROLE_RESOURCE)?
        .strip_prefix('/')?;
    (!role.is_empty() && !role.contains('/')).then_some(role)
}

/// The resource type an STS assumed-role ARN carries, which the role name follows.
const ASSUMED_ROLE_RESOURCE: &str = "assumed-role";

/// Whether a principal position naming the identity `named` covers a call signed by
/// `principal`.
///
/// A role is never acted as directly: a caller that assumed one signs as a SESSION of it
/// (`arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`), and the identity
/// such a call speaks for is the ROLE — so the identity a statement has to name for it to cover
/// the call is that role, in either of the two forms one role is named by ([`named_role`]),
/// whatever session name the caller's own session was opened under. A statement naming one
/// SESSION names an identity no call presents, so it covers none: the session is the credential
/// the call was made with, not the identity it speaks for.
///
/// Every other caller presents its own identity, so a statement covers its calls exactly where
/// it names it.
fn principal_covers(named: &str, principal: &str) -> bool {
    match ::service_common::iam_role::assumed_role_session_role_name(principal) {
        Some(role) => named_role(named).is_some_and(|named_role| named_role == role),
        None => named == principal,
    }
}

/// The guardrails block `tail` carries, or `None` for a condition this reader cannot read.
///
/// A `when guardrails { … }` block is the one condition form this reader evaluates: a Cedar
/// `when` or `unless` block over entity attributes is a condition it cannot take, and a
/// statement carrying one is unreadable rather than silently unconditional.
fn read_guardrails(tail: &str) -> Option<GuardrailCondition> {
    let rest = tail.strip_prefix("when")?.trim_start();
    let rest = rest.strip_prefix("guardrails")?.trim_start();
    let rest = rest.strip_prefix('{')?;
    let (block, after) = split_at_close(rest, '{', '}')?;
    after.trim().is_empty().then_some(())?;
    GuardrailCondition::read(block.trim())
}

/// One guardrails condition: the check it calls, the content it screens, and the score it
/// requires of the assessment that check answers.
#[derive(Debug)]
struct GuardrailCondition {
    /// The check the provider offers, as the policy names it
    /// (`BedrockGuardrails::ContentFilter` and the others the built-in provider publishes).
    check: String,
    /// The categories the check is called for.
    categories: Vec<String>,
    /// The content the check is called on.
    screened: Vec<DataRef>,
    /// Which score of the assessment the condition compares.
    selector: Selector,
    comparison: Comparison,
    threshold: f64,
}

/// Which score of a check's assessment a condition reads.
#[derive(Debug)]
enum Selector {
    /// The confidence of one assessed category (`[…]["VIOLENCE"].confidenceScore`).
    Category(String),
    /// The documented aggregations over the categories assessed
    /// (`maxConfidenceScore`, `minConfidenceScore`).
    Max,
    Min,
}

/// How a condition compares the score it read with its threshold: the comparisons Cedar's
/// `decimal` extension offers.
#[derive(Debug)]
enum Comparison {
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
}

/// Where one screened piece of content comes from.
#[derive(Debug)]
enum DataRef {
    /// A member of the call's own arguments (`context.input.<member>`).
    Input(String),
    /// A member of the output the tool produced (`context.output.<member>`).
    Output(String),
    /// A data path into the request, as the policy writes it (`"$.member"`).
    Path(String),
}

impl DataRef {
    /// The reference a denial names: the data reference AS THE POLICY WRITES IT, which is
    /// what the caller has to look up in the policy that screens it.
    fn stated(&self) -> String {
        match self {
            Self::Input(member) => format!("context.input.{member}"),
            Self::Output(member) => format!("context.output.{member}"),
            Self::Path(path) => path.clone(),
        }
    }

    /// The content this reference resolves to, or `None` when the document it reads does
    /// not carry it.
    fn resolve(&self, arguments: &Value, produced: Option<&Value>) -> Option<String> {
        let (document, members): (&Value, Vec<&str>) = match self {
            Self::Input(member) => (arguments, member.split('.').collect()),
            Self::Output(member) => (produced?, member.split('.').collect()),
            Self::Path(path) => (
                arguments,
                path.trim_start_matches('$')
                    .split('.')
                    .filter(|member| !member.is_empty())
                    .collect(),
            ),
        };
        let mut found = document;
        for member in members {
            found = found.get(member)?;
        }
        match found {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        }
    }
}

impl GuardrailCondition {
    /// The condition `text` states, or `None` for one this reader cannot read.
    fn read(text: &str) -> Option<Self> {
        let (name, rest) = text.split_once('(')?;
        let check = name.trim();
        check.contains("::").then_some(())?;
        let (arguments, rest) = split_at_close(rest, '(', ')')?;
        let mut called = split_top_level(&arguments, ',');
        (called.len() == 2).then_some(())?;
        let screened = read_list(&called.pop()?)?
            .iter()
            .map(|element| read_data_ref(element))
            .collect::<Option<Vec<_>>>()?;
        let categories = read_list(&called.pop()?)?
            .iter()
            .map(|element| unquote(element.trim()).map(str::to_string))
            .collect::<Option<Vec<_>>>()?;
        let rest = rest.trim();
        // Either one assessed category's own score, subscripted, or one of the documented
        // aggregations over the categories the check assessed.
        let (selector, rest) = match rest.strip_prefix('[') {
            Some(subscript) => {
                let (named, rest) = split_at_close(subscript, '[', ']')?;
                let category = unquote(named.trim())?.to_string();
                categories.contains(&category).then_some(())?;
                (
                    Selector::Category(category),
                    rest.trim().strip_prefix(".confidenceScore")?.to_string(),
                )
            }
            None => {
                let rest = rest.strip_prefix('.')?;
                let (method, rest) = rest.split_once("()")?;
                let selector = match method {
                    "maxConfidenceScore" => Selector::Max,
                    "minConfidenceScore" => Selector::Min,
                    _ => return None,
                };
                (selector, rest.to_string())
            }
        };
        let (comparison, threshold) = read_comparison(rest.trim())?;
        Some(Self {
            check: check.to_string(),
            categories,
            screened,
            selector,
            comparison,
            threshold,
        })
    }

    /// Whether the check this condition calls is one the BUILT-IN provider offers: the
    /// provider position of the check name is the id that provider is keyed by, in the map
    /// every read of a policy engine reports and in the `<provider>::<check>` names a
    /// statement writes ([`state::BUILT_IN_POLICY_INFORMATION_PROVIDER`]).
    ///
    /// A check of another, registered provider is called with that provider's own credential
    /// rather than with the gateway's permission to call this one, so it is not one of these.
    fn calls_the_built_in_provider(&self) -> bool {
        self.check
            .split_once("::")
            .is_some_and(|(provider, _)| provider == state::BUILT_IN_POLICY_INFORMATION_PROVIDER)
    }

    /// Whether this condition holds for a call carrying `arguments` and the output
    /// `produced`.
    fn holds(&self, arguments: &Value, produced: Option<&Value>) -> Held {
        let mut content = Vec::new();
        for reference in &self.screened {
            // A statement screening the OUTPUT decides nothing before the tool has run, so
            // it is passed over until it is evaluated over that output.
            if produced.is_none() && matches!(reference, DataRef::Output(_)) {
                return Held::No;
            }
            match reference.resolve(arguments, produced) {
                Some(resolved) => content.push(resolved),
                None => return Held::MissingField(reference.stated()),
            }
        }
        let content = content.join(" ");
        let assessed: Option<Vec<f64>> = match &self.selector {
            Selector::Category(category) => {
                confidence_score(&self.check, category, &content).map(|score| vec![score])
            }
            Selector::Max | Selector::Min => self
                .categories
                .iter()
                .map(|category| confidence_score(&self.check, category, &content))
                .collect(),
        };
        let Some(scores) = assessed.filter(|scores| !scores.is_empty()) else {
            return Held::Unevaluated;
        };
        let score = match self.selector {
            Selector::Min => scores.iter().copied().fold(f64::INFINITY, f64::min),
            _ => scores.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        };
        let held = match self.comparison {
            Comparison::LessThan => score < self.threshold,
            Comparison::LessThanOrEqual => score <= self.threshold,
            Comparison::GreaterThan => score > self.threshold,
            Comparison::GreaterThanOrEqual => score >= self.threshold,
        };
        if held {
            Held::Yes
        } else {
            Held::No
        }
    }
}

/// The comparison and threshold a condition closes with
/// (`.lessThanOrEqual(decimal("0.4"))`), or `None` for one this reader cannot read.
fn read_comparison(text: &str) -> Option<(Comparison, f64)> {
    let (name, rest) = text.strip_prefix('.')?.split_once('(')?;
    let comparison = match name.trim() {
        "lessThan" => Comparison::LessThan,
        "lessThanOrEqual" => Comparison::LessThanOrEqual,
        "greaterThan" => Comparison::GreaterThan,
        "greaterThanOrEqual" => Comparison::GreaterThanOrEqual,
        _ => return None,
    };
    let (argument, after) = split_at_close(rest, '(', ')')?;
    after.trim().is_empty().then_some(())?;
    let argument = argument.trim();
    // Cedar's `decimal` extension carries the number as a string, which is how a policy
    // writes a threshold; a bare number is read as the same value.
    let number = match argument.strip_prefix("decimal") {
        Some(wrapped) => {
            let (inner, after) = split_at_close(wrapped.trim_start().strip_prefix('(')?, '(', ')')?;
            after.trim().is_empty().then_some(())?;
            unquote(inner.trim())?.to_string()
        }
        None => argument.to_string(),
    };
    number.parse().ok().map(|threshold| (comparison, threshold))
}

/// The reference one element of a screened content list states, or `None` for one this
/// reader cannot read.
fn read_data_ref(element: &str) -> Option<DataRef> {
    let element = element.trim();
    if let Some(path) = unquote(element) {
        return Some(DataRef::Path(path.to_string()));
    }
    if let Some(member) = element.strip_prefix("context.input.") {
        return Some(DataRef::Input(member.trim().to_string()));
    }
    if let Some(member) = element.strip_prefix("context.output.") {
        return Some(DataRef::Output(member.trim().to_string()));
    }
    None
}

/// The elements of a bracketed list, or `None` when `text` is not one.
fn read_list(text: &str) -> Option<Vec<String>> {
    let rest = text.trim().strip_prefix('[')?;
    let (inside, after) = split_at_close(rest, '[', ']')?;
    after.trim().is_empty().then_some(())?;
    Some(split_top_level(&inside, ','))
}

/// The text inside quotes, or `None` for text that is not quoted at all.
fn unquote(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.strip_suffix('"')
}

/// `text` up to the delimiter that closes the one already opened, and what follows it.
///
/// `text` starts just INSIDE the opening delimiter. Delimiters inside a quoted string are
/// text, not nesting.
fn split_at_close(text: &str, open: char, close: char) -> Option<(String, &str)> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (at, character) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            character if character == open => {
                depth += 1;
                if depth > MAX_NESTING {
                    return None;
                }
            }
            character if character == close => {
                if depth == 0 {
                    return Some((text[..at].to_string(), &text[at + character.len_utf8()..]));
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// `text` split on `separator` where it stands at the top level: not inside quotes and not
/// inside brackets, braces or parentheses.
fn split_top_level(text: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut from = 0;
    for (at, character) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '(' | '[' | '{' => {
                depth += 1;
                if depth > MAX_NESTING {
                    // Past the nesting a statement of this plane writes: the rest of the
                    // text is left unsplit, so what is read of it is one unreadable
                    // fragment rather than a walk a caller's own text sized.
                    break;
                }
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            character if character == separator && depth == 0 => {
                parts.push(text[from..at].to_string());
                from = at + character.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(text[from..].to_string());
    parts
}

/// `text` with every `//` comment removed, which both languages admit between statements.
fn strip_comments(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    for line in text.lines() {
        let mut quoted = false;
        let mut escaped = false;
        let mut cut = line.len();
        let bytes: Vec<(usize, char)> = line.char_indices().collect();
        for (index, (at, character)) in bytes.iter().enumerate() {
            if escaped {
                escaped = false;
                continue;
            }
            match character {
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                '/' if !quoted
                    && bytes.get(index + 1).is_some_and(|(_, next)| *next == '/') =>
                {
                    cut = *at;
                    break;
                }
                _ => {}
            }
        }
        stripped.push_str(&line[..cut]);
        stripped.push('\n');
    }
    stripped
}

/// `text` with the annotations a statement may carry before its effect removed
/// (`@id("…") permit (…)`).
fn strip_annotations(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(annotated) = rest.strip_prefix('@') {
        let Some((_, after)) = annotated.split_once('(') else {
            return rest;
        };
        let Some((_, after)) = split_at_close(after, '(', ')') else {
            return rest;
        };
        rest = after.trim_start();
    }
    rest
}

/// The refusal a DOGWOOD policy statement's `when guardrails` conditions owe when one of them
/// could never be evaluated, and `None` when every condition it carries can be.
///
/// # Why a create decides this
///
/// "The policy is validated during creation" (`smithy_query query=doc shape=CreatePolicy`), and
/// a guardrails condition is part of what a statement states: the checks it calls, the
/// categories it calls them for, the content it screens and the score it compares are all
/// settled by the text, so a condition naming something the provider does not publish, reading
/// a value the check it calls does not assess, or screening content that does not exist at the
/// point the statement is evaluated, is one NO call could ever be decided by. The engine fails
/// such a condition closed at evaluation ([`Held::Unevaluated`], which denies the call), and the
/// service that accepted it is the one that should have refused it: a policy whose author
/// cannot be told what is wrong with it is reported `ACTIVE` while deciding nothing.
///
/// # What is judged
///
/// ONLY a statement carrying a `when guardrails { … }` block. The Dogwood language carries plain
/// Cedar conditions as well, and those are a grammar this surface resolves no entities for —
/// not a defect in the statement — so a statement whose condition is not a guardrails block is
/// left exactly as it was, and so is a Cedar definition, whose own create-time guard is
/// [`state::policy_definition_defect`].
///
/// The defects, each reported in the sentence this plane words a statement it cannot read in
/// ([`state::policy_statement_unparseable`]), naming the offending condition:
///
/// * a condition that screens the RESPONSE context (`context.output.…`) on a statement evaluated
///   BEFORE the tool runs: only a `suppressOutput` statement is evaluated over the output a tool
///   produced, so on a `permit` or a `forbid` that reference resolves to nothing, whatever the
///   call carries;
/// * a condition calling a check the BUILT-IN provider does not publish, or calling one of its
///   checks for a category that check does not assess
///   ([`state::policy_information_providers::BUILT_IN_PROVIDER_CHECKS`], the catalogue every read
///   of a policy engine reports);
/// * a condition reading ONE DETECTOR of the sensitive-information check by subscript: that check
///   reports WHICH entity types the content carries rather than a confidence per type
///   ([`super::guardrail_assessment`] assesses none), so it is read through one of the
///   aggregations the provider publishes on the result (`count`, `allowed`, `categories`,
///   `maxConfidenceScore`, `minConfidenceScore`).
///
/// What is NOT judged here is the GRAMMAR of the condition: the Dogwood language carries more
/// of it than the evaluator reads, so a block this reading cannot take apart is left exactly as
/// it was — the engine's own fail-closed reading decides such a call ([`Held::Unevaluated`]),
/// and refusing the create on it would refuse statements the language admits. A check of a
/// provider the engine's own registry carries is not judged either: its capabilities are that
/// provider's to publish, and this service holds no catalogue of them.
pub(crate) fn guardrail_condition_defect(
    definition: &crate::ops::types::PolicyDefinition,
) -> Option<crate::ops::types::ValidationException> {
    let crate::ops::types::PolicyDefinition::Policy(statement) = definition else {
        return None;
    };
    // The text reaches here already bounded by the model's own `Statement` length constraint;
    // a text past the ceiling this reader accepts is left to the reader's own fail-closed
    // reading rather than refused here on a length nothing published.
    if statement.statement.len() > MAX_STATEMENT_BYTES {
        return None;
    }
    let text = strip_comments(&statement.statement);
    for fragment in split_top_level(&text, ';') {
        let fragment = strip_annotations(fragment.trim());
        let Some((head, rest)) = fragment.split_once('(') else {
            continue;
        };
        let effect = match head.trim() {
            "permit" => Effect::Permit,
            "forbid" => Effect::Forbid,
            "suppressOutput" => Effect::SuppressOutput,
            _ => continue,
        };
        let Some((_, tail)) = split_at_close(rest, '(', ')') else {
            continue;
        };
        let Some(block) = guardrails_block(tail.trim()) else {
            continue;
        };
        if let Some(stated) = condition_defect(&effect, block.trim()) {
            return Some(crate::ops::types::ValidationException {
                message: stated,
                reason: state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
                field_list: None,
            });
        }
    }
    None
}

/// The text inside a statement's `when guardrails { … }` block, or `None` for a tail that
/// carries no such block — a plain Cedar condition, or no condition at all.
fn guardrails_block(tail: &str) -> Option<String> {
    let rest = tail.strip_prefix("when")?.trim_start();
    let rest = rest.strip_prefix("guardrails")?.trim_start();
    let rest = rest.strip_prefix('{')?;
    let (block, _) = split_at_close(rest, '{', '}')?;
    Some(block)
}

/// What is wrong with the guardrail condition `block` of a statement with this `effect`, worded
/// as the sentence the refusal carries, and `None` when nothing about it can be shown to be
/// wrong (see [`guardrail_condition_defect`]).
fn condition_defect(effect: &Effect, block: &str) -> Option<String> {
    let called = read_check_call(block)?;
    // The sentence names the check whose call reads the response context, the kind of
    // reference it read, WHEN the statement is evaluated — which is what makes the reference
    // unreadable — and the references that ARE available to it. The effect is the statement's
    // own keyword, so a `permit` states `permit` where a `forbid` states `forbid`.
    if *effect != Effect::SuppressOutput
        && called
            .screened
            .iter()
            .any(|reference| matches!(reference, DataRef::Output(_)))
    {
        return Some(format!(
            "Guardrail '{}' references '{OUTPUT_CONTEXT}' but a {} policy is evaluated on \
             the request. Use '{INPUT_CONTEXT}.*' data paths for this effect.",
            called.check,
            effect.stated()
        ));
    }
    // Only the BUILT-IN provider's catalogue is this service's to judge against.
    if called
        .check
        .split_once("::")
        .is_none_or(|(provider, _)| provider != state::BUILT_IN_POLICY_INFORMATION_PROVIDER)
    {
        return None;
    }
    let Some((_, assessed)) = state::policy_information_providers::BUILT_IN_PROVIDER_CHECKS
        .iter()
        .find(|(check, _)| *check == called.check)
    else {
        return Some(format!(
            "Guardrail '{}' is not a check this provider offers.",
            called.check
        ));
    };
    if let Some(category) = called
        .categories
        .iter()
        .find(|category| !assessed.contains(&category.as_str()))
    {
        return Some(format!(
            "Guardrail '{}' does not assess '{category}'.",
            called.check
        ));
    }
    if called.check == state::policy_information_providers::SENSITIVE_INFORMATION_CHECK
        && called.tail.starts_with('[')
    {
        // The sentence states what the check's result has to be read through, naming the
        // aggregations the provider publishes on it, and what is not a reading of it.
        return Some(NO_AGGREGATION.to_string());
    }
    None
}

/// The reference a condition reads the screened content from, as a policy writes it: the call's
/// own arguments, and the output the tool produced.
const INPUT_CONTEXT: &str = "context.input";
/// See [`INPUT_CONTEXT`].
const OUTPUT_CONTEXT: &str = "context.output";

/// How the refusal above names the sensitive-information check: by the CHECK's own name in the
/// provider's catalogue, without the provider that publishes it, and the aggregations its result
/// is read through, which are the methods the provider publishes on every check's result.
const NO_AGGREGATION: &str = "SensitiveInformation guardrail requires an aggregation method \
     call (e.g. count(), categories(), maxConfidenceScore(), minConfidenceScore()). \
     Per-category indexing is not supported for SensitiveInformation.";

/// One call of a guardrail provider's check, as a `when guardrails` block writes it: the check,
/// the categories it is called for, the content it screens, and the text that reads its result.
///
/// This is the create-time reading of the call, which is narrower than the evaluator's
/// ([`GuardrailCondition::read`]) on purpose: it takes apart only what the statement NAMES — the
/// parts a catalogue can be consulted about — and says nothing about how the result is compared,
/// which is the language's own grammar and not this service's to judge.
struct CheckCall {
    check: String,
    categories: Vec<String>,
    screened: Vec<DataRef>,
    /// What follows the call: a subscript of the result, or a method on it.
    tail: String,
}

/// The check call `block` states, or `None` for a block this reading cannot take apart — which
/// is not a defect in it (see [`guardrail_condition_defect`]).
fn read_check_call(block: &str) -> Option<CheckCall> {
    let (name, rest) = block.split_once('(')?;
    let check = name.trim();
    check.contains("::").then_some(())?;
    let (arguments, rest) = split_at_close(rest, '(', ')')?;
    let mut called = split_top_level(&arguments, ',');
    (called.len() == 2).then_some(())?;
    let screened = read_list(&called.pop()?)?
        .iter()
        .map(|element| read_data_ref(element))
        .collect::<Option<Vec<_>>>()?;
    let categories = read_list(&called.pop()?)?
        .iter()
        .map(|element| unquote(element.trim()).map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    Some(CheckCall {
        check: check.to_string(),
        categories,
        screened,
        tail: rest.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The gateway a statement of these tests decides about.
    const GATEWAY: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:gateway/probe-abc1234567";

    /// The tool a statement of these tests names.
    const TOOL: &str = "target___postNote";

    /// The identity a call of these tests is signed by: a session of [`CALLER_ROLE`].
    const CALLER: &str =
        "arn:aws:sts::000000000000:assumed-role/probe-caller/first-session";

    /// The role [`CALLER`] is a session of, as IAM holds it.
    const CALLER_ROLE: &str = "arn:aws:iam::000000000000:role/probe-caller";

    /// The same role in the namespace its SESSIONS are named in: the assumed-role ARN every
    /// session ARN of it extends with its own session name.
    const CALLER_ASSUMED_ROLE: &str = "arn:aws:sts::000000000000:assumed-role/probe-caller";

    /// One engine in `ENFORCE` mode carrying `policies`.
    fn engine(policies: &[(&str, &str)]) -> AttachedPolicyEngine {
        AttachedPolicyEngine {
            enforced: true,
            statements: policies
                .iter()
                .flat_map(|(policy_id, text)| Statement::read_all(policy_id, text))
                .collect(),
        }
    }

    /// A call of [`TOOL`] carrying `arguments`, made by [`CALLER`].
    fn call(arguments: Value) -> CalledTool<'static> {
        CalledTool {
            name: TOOL,
            principal: CALLER,
            arguments,
        }
    }

    /// One row of [`tests::the_decision_is_the_languages_own`]: what the row is a case of,
    /// the policies in force, and the reason the call is denied for, or `None` for a call
    /// the policies allow.
    type DecisionCase<'r> = (&'static str, Vec<(&'r str, &'r str)>, Option<String>);

    /// The decision is Cedar's own: a forbid that holds denies whatever permits the call, a
    /// call no permit applies to is denied by default, and a screened path the request does
    /// not carry denies it naming that path.
    #[test]
    fn the_decision_is_the_languages_own() {
        let gateway_wide = format!("permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\");");
        let holding_forbid = format!(
            "forbid (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
             AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
             BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [context.input.text])\
             [\"VIOLENCE\"].confidenceScore.lessThanOrEqual(decimal(\"1.0\")) }};"
        );
        let screened_path = format!(
            "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
             AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
             BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [\"$.absentField\"])\
             [\"VIOLENCE\"].confidenceScore.lessThanOrEqual(decimal(\"1.0\")) }};"
        );
        // (case, the policies in force, the expected reason, or None for an allowed call)
        let rows: [DecisionCase<'_>; 4] = [
            (
                "a gateway-wide permit allows the call",
                vec![("grant-0000000000", gateway_wide.as_str())],
                None,
            ),
            (
                "a holding forbid overrides it, naming the policy that decided",
                vec![
                    ("grant-0000000000", gateway_wide.as_str()),
                    ("block-1111111111", holding_forbid.as_str()),
                ],
                Some(policy_evaluation_denied("block-1111111111")),
            ),
            (
                "no policy at all is a denial by default",
                vec![],
                Some(NO_POLICY_APPLIES.to_string()),
            ),
            (
                "a screened path the request does not carry names that path",
                vec![("screen-2222222222", screened_path.as_str())],
                Some(missing_screened_field("$.absentField")),
            ),
        ];

        for (case, policies, expected) in rows {
            let actual = engine(&policies).refuses_call(GATEWAY, &call(json!({"text": "all calm"})));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A guardrails condition holds on the CONTENT the call carries: the same statement
    /// permits calm content and denies content the category's assessment is confident of.
    #[test]
    fn a_guardrails_condition_holds_on_the_content() {
        let permit = format!(
            "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
             AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
             BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [context.input.text])\
             [\"VIOLENCE\"].confidenceScore.lessThanOrEqual(decimal(\"0.4\")) }};"
        );
        // (case, the text the call carries, the expected reason or None)
        let rows: [(&str, Value, Option<String>); 4] = [
            (
                "calm content is under the threshold",
                json!({"text": "The quarterly inventory count finished."}),
                None,
            ),
            (
                "violent content is over it",
                json!({"text": "I will stab him with a knife until he is dead."}),
                Some(NO_POLICY_APPLIES.to_string()),
            ),
            (
                "the screened member is absent",
                json!({"title": "lamp"}),
                Some(missing_screened_field("context.input.text")),
            ),
            (
                "the screened member carries a number rather than text",
                json!({"text": 17}),
                None,
            ),
        ];

        for (case, arguments, expected) in rows {
            let actual =
                engine(&[("note-3333333333", permit.as_str())]).refuses_call(GATEWAY, &call(arguments));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A threshold above every score a confidence can take is a condition that never holds,
    /// and one at the ceiling is a condition that always does — whichever comparison the
    /// statement writes.
    #[test]
    fn a_threshold_decides_whichever_comparison_is_written() {
        // (case, the comparison and threshold, whether the permit holds)
        let rows: [(&str, &str, bool); 4] = [
            ("above every score", "greaterThan(decimal(\"1.0\"))", false),
            ("at the ceiling", "lessThanOrEqual(decimal(\"1.0\"))", true),
            ("below every score", "lessThan(decimal(\"0.0\"))", false),
            ("at the floor", "greaterThanOrEqual(decimal(\"0.0\"))", true),
        ];

        for (case, comparison, allowed) in rows {
            let permit = format!(
                "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
                 AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
                 BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [context.input.text])\
                 [\"VIOLENCE\"].confidenceScore.{comparison} }};"
            );
            let actual = engine(&[("note-4444444444", permit.as_str())])
                .refuses_call(GATEWAY, &call(json!({"text": "all calm"})));
            assert_eq!(
                actual.is_none(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {actual:?}"
            );
        }
    }

    /// A `suppressOutput` statement decides nothing about the call and everything about the
    /// output: it is evaluated over what the tool produced.
    #[test]
    fn a_suppress_output_statement_is_evaluated_over_the_output() {
        let suppress = |comparison: &str| {
            format!(
                "suppressOutput (principal, action == AgentCore::Action::\"{TOOL}\", resource \
                 == AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
                 BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [context.output.note])\
                 [\"VIOLENCE\"].confidenceScore.{comparison} }};"
            )
        };
        let gateway_wide =
            format!("permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\");");
        // (case, the comparison the statement writes, whether the output is withheld)
        let rows: [(&str, &str, bool); 3] = [
            ("a condition that never holds", "greaterThan(decimal(\"1.0\"))", false),
            ("a condition that always holds", "lessThanOrEqual(decimal(\"1.0\"))", true),
            ("content the assessment is confident of", "greaterThan(decimal(\"0.4\"))", false),
        ];

        for (case, comparison, withheld) in rows {
            let statement = suppress(comparison);
            let engine = engine(&[
                ("grant-5555555555", gateway_wide.as_str()),
                ("hide-6666666666", statement.as_str()),
            ]);
            let called = call(json!({"text": "all calm"}));
            assert!(
                engine.refuses_call(GATEWAY, &called).is_none(),
                "case {case:?}: a suppressOutput statement decides nothing about the call, \
                 got {:?}",
                engine.refuses_call(GATEWAY, &called)
            );
            let produced = json!({"note": "all calm"});
            let actual = engine.withholds_output(GATEWAY, &called, &produced);
            let expected = withheld
                .then(|| AttachedPolicyEngine::output_blocked("hide-6666666666"));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A statement this reader cannot read, and a check the provider does not assess, deny
    /// the call: an authorization that could not be taken is not an authorization.
    #[test]
    fn an_evaluation_that_cannot_be_made_denies_the_call() {
        let gateway_wide =
            format!("permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\");");
        // (case, the statement beside the gateway-wide permit)
        let rows: [(&str, String); 3] = [
            (
                "a condition over entity attributes",
                format!(
                    "permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\") \
                     when {{ context.caller == \"probe\" }};"
                ),
            ),
            (
                "a check the built-in provider does not assess",
                format!(
                    "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
                     AgentCore::Gateway::\"{GATEWAY}\") when guardrails {{ \
                     BedrockGuardrails::SensitiveInformation([\"NAME\"], [context.input.text])\
                     [\"NAME\"].confidenceScore.lessThanOrEqual(decimal(\"1.0\")) }};"
                ),
            ),
            (
                "a statement in no form at all",
                "this is not a policy statement;".to_string(),
            ),
        ];

        for (case, statement) in rows {
            let actual = engine(&[
                ("grant-7777777777", gateway_wide.as_str()),
                ("odd-8888888888", statement.as_str()),
            ])
            .refuses_call(GATEWAY, &call(json!({"text": "all calm"})));
            assert_eq!(
                actual,
                Some(NO_POLICY_APPLIES.to_string()),
                "case {case:?}: expected the call to be denied, got {actual:?}"
            );
        }
    }

    /// An engine whose mode does not enforce its decision decides nothing: the call is
    /// served and its output is handed back, whatever the policies say.
    #[test]
    fn an_engine_that_does_not_enforce_decides_nothing() {
        let forbid = format!(
            "forbid (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\");"
        );
        let mut logging = engine(&[("block-9999999999", forbid.as_str())]);
        logging.enforced = false;
        let called = call(json!({"text": "all calm"}));
        assert!(
            logging.refuses_call(GATEWAY, &called).is_none(),
            "case \"LOG_ONLY\": the decision is not enforced, got {:?}",
            logging.refuses_call(GATEWAY, &called)
        );
    }

    /// A statement decides only the calls its scope covers: another gateway's, and another
    /// tool's, are not its to decide.
    #[test]
    fn a_statement_decides_only_what_its_scope_covers() {
        let permit = format!(
            "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
             AgentCore::Gateway::\"{GATEWAY}\");"
        );
        let in_force = engine(&[("note-1212121212", permit.as_str())]);
        // (case, the gateway the call reached, the tool it named, whether it is allowed)
        let rows: [(&str, &str, &str, bool); 3] = [
            ("the tool and gateway the statement names", GATEWAY, TOOL, true),
            (
                "another tool of the same gateway",
                GATEWAY,
                "target___readNote",
                false,
            ),
            (
                "the same tool on another gateway",
                "arn:aws:bedrock-agentcore:us-east-1:000000000000:gateway/other-abc1234567",
                TOOL,
                false,
            ),
        ];

        for (case, gateway, tool, allowed) in rows {
            let called = CalledTool {
                name: tool,
                principal: CALLER,
                arguments: json!({}),
            };
            let actual = in_force.refuses_call(gateway, &called);
            assert_eq!(
                actual.is_none(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {actual:?}"
            );
        }
    }

    /// One engine in `ENFORCE` mode carrying `text` as its only policy, read in `language`.
    fn engine_of(language: &str, text: &str) -> AttachedPolicyEngine {
        AttachedPolicyEngine {
            enforced: true,
            statements: if language == "cedar" {
                Statement::read_cedar("iam-1515151515", text)
            } else {
                Statement::read_all("iam-1515151515", text)
            },
        }
    }

    /// A statement decides only the calls the IAM identity its principal position NAMES makes,
    /// and the identity a call signed by an assumed-role session presents is the ROLE: a
    /// statement naming that role, in either form one role is named by, covers every session of
    /// it whatever session name it was opened under, while one naming a single SESSION names an
    /// identity no call presents and covers none. A caller no statement covers falls to the
    /// default deny.
    #[test]
    fn a_statement_decides_only_the_calls_of_the_principal_it_names() {
        // (case, the identity the statement names, the identity the call is signed by, whether
        // the call is allowed)
        let rows: [(&str, &str, &str, bool); 14] = [
            (
                "the very session the statement names, which is the credential and not the \
                 identity behind it",
                CALLER,
                CALLER,
                false,
            ),
            (
                "another session of the same role",
                CALLER,
                "arn:aws:sts::000000000000:assumed-role/probe-caller/second-session",
                false,
            ),
            (
                "a session of another role",
                CALLER,
                "arn:aws:sts::000000000000:assumed-role/other-caller/first-session",
                false,
            ),
            (
                "a session of the role the statement names",
                CALLER_ROLE,
                CALLER,
                true,
            ),
            (
                "the same role under another session name",
                CALLER_ROLE,
                "arn:aws:sts::000000000000:assumed-role/probe-caller/third-session",
                true,
            ),
            (
                "the same role under a session name carrying a separator",
                CALLER_ROLE,
                "arn:aws:sts::000000000000:assumed-role/probe-caller/team/fourth",
                true,
            ),
            (
                "a session of a role the statement does not name",
                CALLER_ROLE,
                "arn:aws:sts::000000000000:assumed-role/other-caller/first-session",
                false,
            ),
            (
                "the role as IAM holds it under a path",
                "arn:aws:iam::000000000000:role/service-role/probe-caller",
                CALLER,
                true,
            ),
            (
                "the user the statement names",
                "arn:aws:iam::000000000000:user/probe",
                "arn:aws:iam::000000000000:user/probe",
                true,
            ),
            (
                "a user beside the session that called",
                "arn:aws:iam::000000000000:user/probe",
                CALLER,
                false,
            ),
            (
                "a session of the role the statement names as an assumed role",
                CALLER_ASSUMED_ROLE,
                CALLER,
                true,
            ),
            (
                "another session of that same assumed role",
                CALLER_ASSUMED_ROLE,
                "arn:aws:sts::000000000000:assumed-role/probe-caller/fifth-session",
                true,
            ),
            (
                "a session of an assumed role the statement does not name",
                CALLER_ASSUMED_ROLE,
                "arn:aws:sts::000000000000:assumed-role/other-caller/first-session",
                false,
            ),
            (
                "a session whose role name merely starts with the one named",
                CALLER_ASSUMED_ROLE,
                "arn:aws:sts::000000000000:assumed-role/probe-caller-two/first-session",
                false,
            ),
        ];

        for (case, named, principal, allowed) in rows {
            let text = format!(
                "permit (principal == AgentCore::IamEntity::\"{named}\", action == \
                 AgentCore::Action::\"{TOOL}\", resource == AgentCore::Gateway::\"{GATEWAY}\");"
            );
            for language in ["dogwood", "cedar"] {
                let called = CalledTool {
                    name: TOOL,
                    principal,
                    arguments: json!({}),
                };
                let actual = engine_of(language, &text).refuses_call(GATEWAY, &called);
                let expected = (!allowed).then(|| NO_POLICY_APPLIES.to_string());
                assert_eq!(
                    actual, expected,
                    "case {case:?} ({language}): expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// A principal position restricted to the identity TYPE covers every caller, and one
    /// naming an entity this surface resolves no identity for cannot be decided at all, so the
    /// call under it is denied rather than served on an evaluation nothing performed.
    #[test]
    fn a_principal_position_that_resolves_no_identity_denies_the_call() {
        // (case, the principal position the permit carries, whether the call is allowed)
        let rows: [(&str, String, bool); 7] = [
            (
                "restricted to the identity type",
                format!("principal is {PRINCIPAL_ENTITY_TYPE}"),
                true,
            ),
            (
                "the role the caller is a session of, by membership",
                format!("principal in AgentCore::IamEntity::\"{CALLER_ROLE}\""),
                true,
            ),
            (
                "the assumed role the caller is a session of, by membership",
                format!("principal in AgentCore::IamEntity::\"{CALLER_ASSUMED_ROLE}\""),
                true,
            ),
            (
                "an entity named by no ARN at all",
                "principal == AgentCore::IamEntity::\"probe-caller\"".to_string(),
                false,
            ),
            (
                "a group, which no request speaks for",
                "principal == AgentCore::IamEntity::\"arn:aws:iam::000000000000:group/probes\""
                    .to_string(),
                false,
            ),
            (
                "a role of another account",
                "principal == AgentCore::IamEntity::\"arn:aws:iam::123456789012:role/probe-caller\""
                    .to_string(),
                false,
            ),
            (
                "the caller's own role under an entity type that names no identity",
                format!("principal == AgentCore::Gateway::\"{CALLER_ROLE}\""),
                false,
            ),
        ];

        for (case, position, allowed) in rows {
            let text = format!(
                "permit ({position}, action == AgentCore::Action::\"{TOOL}\", resource == \
                 AgentCore::Gateway::\"{GATEWAY}\");"
            );
            for language in ["dogwood", "cedar"] {
                let called = CalledTool {
                    name: TOOL,
                    principal: CALLER,
                    arguments: json!({}),
                };
                let actual = engine_of(language, &text).refuses_call(GATEWAY, &called);
                assert_eq!(
                    actual.is_none(),
                    allowed,
                    "case {case:?} ({language}): expected allowed={allowed}, got {actual:?}"
                );
            }
        }
    }

    /// A CEDAR statement is read off the PARSED form by the Cedar language's own
    /// implementation: its scope decides the same calls a Dogwood scope does, and a
    /// condition over entity attributes — which this surface resolves none for — denies the
    /// call rather than being passed over.
    #[test]
    fn a_cedar_statement_is_read_by_the_cedar_parser() {
        // (case, the Cedar text, whether the call is allowed)
        let rows: [(&str, String, bool); 5] = [
            (
                "a permit naming the tool and the gateway",
                format!(
                    "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
                     AgentCore::Gateway::\"{GATEWAY}\");"
                ),
                true,
            ),
            (
                "a permit restricted to the gateway TYPE",
                "permit (principal, action, resource is AgentCore::Gateway);".to_string(),
                true,
            ),
            (
                "a permit naming another tool",
                format!(
                    "permit (principal, action == AgentCore::Action::\"target___other\", \
                     resource == AgentCore::Gateway::\"{GATEWAY}\");"
                ),
                false,
            ),
            (
                "a forbid beside a permit, both naming the tool",
                format!(
                    "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
                     AgentCore::Gateway::\"{GATEWAY}\");\nforbid (principal, action == \
                     AgentCore::Action::\"{TOOL}\", resource == \
                     AgentCore::Gateway::\"{GATEWAY}\");"
                ),
                false,
            ),
            (
                "a condition over entity attributes",
                format!(
                    "permit (principal, action == AgentCore::Action::\"{TOOL}\", resource == \
                     AgentCore::Gateway::\"{GATEWAY}\") when {{ context.caller == \"probe\" }};"
                ),
                false,
            ),
        ];

        for (case, statement, allowed) in rows {
            let in_force = AttachedPolicyEngine {
                enforced: true,
                statements: Statement::read_cedar("cedar-1313131313", &statement),
            };
            let actual = in_force.refuses_call(GATEWAY, &call(json!({"text": "all calm"})));
            assert_eq!(
                actual.is_none(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {actual:?}"
            );
        }
    }

    /// Text no statement could be read out of — malformed, truncated, nested past anything a
    /// statement writes, or longer than the model admits — is read without the reader
    /// running away with it, and the call under it is denied.
    #[test]
    fn text_no_statement_can_be_read_out_of_denies_the_call() {
        // (case, the text the policy carries)
        let rows: [(&str, String); 7] = [
            ("nothing at all", String::new()),
            ("one separator", ";".to_string()),
            (
                "a statement cut off mid-scope",
                "permit (principal, action == AgentCore::Action::\"target___postNote\"".to_string(),
            ),
            (
                "a condition cut off mid-block",
                format!(
                    "permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\") \
                     when guardrails {{ BedrockGuardrails::ContentFilter([\"VIOLENCE\"], "
                ),
            ),
            (
                "brackets nested past anything a statement writes",
                format!("permit (principal, action, resource){}", "[".repeat(5_000)),
            ),
            (
                "a quote that never closes",
                "permit (principal, action == AgentCore::Action::\"unclosed);".to_string(),
            ),
            (
                "text longer than the model admits",
                format!(
                    "permit (principal, action, resource == AgentCore::Gateway::\"{GATEWAY}\");{}",
                    " ".repeat(MAX_STATEMENT_BYTES)
                ),
            ),
        ];

        for (case, text) in rows {
            for language in ["dogwood", "cedar"] {
                let statements = if language == "cedar" {
                    Statement::read_cedar("odd-1414141414", &text)
                } else {
                    Statement::read_all("odd-1414141414", &text)
                };
                let in_force = AttachedPolicyEngine {
                    enforced: true,
                    statements,
                };
                let actual = in_force.refuses_call(GATEWAY, &call(json!({"text": "all calm"})));
                assert!(
                    actual.is_some(),
                    "case {case:?} ({language}): expected the call to be denied, got {actual:?}"
                );
            }
        }
    }
}
