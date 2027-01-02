// SPDX-License-Identifier: CC0-1.0

//! What a caller that has not enabled the Security Hub **V2** service is refused with — the
//! decision taken in front of every V2 operation, from the one resource those operations work
//! inside.
//!
//! # The rule
//!
//! The V2 API family works inside one service resource: the subscription
//! `EnableSecurityHubV2` creates for an account and Region ("enables the service in account
//! for the current Amazon Web Services Region", `smithy_query(query="doc",
//! shape="EnableSecurityHubV2")`), which [`crate::state::HubV2`] holds. An account that has
//! not enabled the service holds nothing for those operations to work in, so a V2 call from
//! it is refused for the precondition that failed rather than for what the request carries —
//! and WHICH refusal that is depends on what the operation addresses:
//!
//! * the OCSF FINDINGS plane — the operations the model binds under the findings resource
//!   (`/findingsv2`, `/findingsv2/statistics`, `/findingsv2/batchupdatev2` and
//!   `/findingsTrendsv2`), whose IAM actions are Security Hub's own findings actions — is
//!   refused at AUTHORIZATION, with the modelled `AccessDeniedException` (HTTP 403) naming
//!   the principal and that action ([`Precondition::Unauthorized`]). Authorization settles
//!   whether a call may be made at all, which is taken before a request's parameters are read,
//!   so such a call reads that refusal whatever its payload carries — the recordings show it
//!   for a page size past a published ceiling and for a timestamp nothing can parse;
//! * every other V2 operation is ADMITTED, so the request's own parameters are checked first
//!   ([`super::validation`], the layer those operations are served behind), and the absent
//!   subscription is then reported as the `ConflictException` (HTTP 409) its model declares —
//!   "The request causes conflict with the current state of the service resource",
//!   [`crate::state::hub_v2_not_enabled_message`] ([`Precondition::Conflict`]) — or, where its
//!   model declares no conflict shape, not reported at all: the operation itself answers.
//!
//! Which refusal an admitted operation answers follows from WHAT IT ADDRESSES, not from
//! which shapes its model happens to declare. An operation whose own resource IS the
//! subscription — the `/hubv2` family: `DescribeSecurityHubV2`, `UpdateSecurityHubV2` and the
//! feature opt-ins — states its absence as the NOT-FOUND those operations declare, which this
//! service words for that resource ([`crate::state::HUB_V2_NOT_FOUND_MESSAGE`]). Every other
//! admitted operation addresses a resource that lives INSIDE the subscription (a V2 automation
//! rule, an aggregator), which the request did not ask about, so an account that enabled
//! nothing for it to live in reads the CONFLICT where the operation's model declares one — a
//! not-found of theirs is reserved for a handle naming no such resource of a subscription that
//! does exist.
//!
//! An operation of that second group whose model ALSO declares the not-found takes the
//! decision in its own handler rather than at this gate: its handle is a `@httpLabel` whose
//! FORM the model does not state, so the check that refuses a malformed one — which precedes
//! every question about this service's state, as a caller-input defect does — is the
//! operation's own, and the two refusals have to be ordered together
//! (`crate::ops::get_automation_rule_v2`). [`REPORTED_AS_A_CONFLICT`] is therefore the
//! operations that answer it HERE: those of the second group whose model declares no not-found
//! at all, so nothing of theirs has to be ordered in front of it.
//!
//! The sentence an unauthorized call reads is the one IAM states for a call the caller may not
//! perform: `User: ` the principal, ` is not authorized to perform: ` the action
//! ([`not_authorized`]). The principal is the identity every request this emulator serves
//! speaks for, read from the shared definition of it, so the identity this service refuses
//! in the name of is the one every other service of this emulator names and the one
//! `sts:GetCallerIdentity` reports.
//!
//! # The action a refusal names
//!
//! The action is `<this service's ARN namespace>:<the action the operation authorizes
//! against>` — which is NOT always the operation's own name: the model documents
//! `GetFindingsV2` as using `securityhub:GetFindings` ("`GetFindings` and `GetFindingsV2`
//! both use `securityhub:GetFindings` in the `Action` element of an IAM policy statement"),
//! `GetFindingStatisticsV2` as using `securityhub:GetAdhocInsightResults`, and
//! `BatchUpdateFindingsV2` as using `securityhub:BatchUpdateFindings`. Those overrides are
//! read off the model's own documentation, and
//! `every_action_is_the_one_the_model_documents` holds [`AUTHORIZED_ACTION`] to it, so an
//! operation whose documentation names another action fails there rather than silently
//! blaming the wrong one.
//!
//! # Which operations stand behind it
//!
//! The V2 operations whose model declares `AccessDeniedException` and no not-found shape, bar
//! two that are not work INSIDE the service: `EnableSecurityHubV2`, which is the call that
//! CREATES the subscription, and `DescribeProductsV2`, which reports the service's own
//! published product catalog and so answers every caller, subscribed or not, exactly as the
//! other catalog reads of this service do ([`crate::state::not_subscribed_message`] states
//! that split). [`REFUSED_AS_UNAUTHORIZED`] is the findings plane among them and
//! [`REPORTED_AS_A_CONFLICT`] those of the rest whose model declares the conflict shape; both
//! are read off the model by `every_gated_operation_is_the_model_s_own` rather than from a
//! second list written here.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::ops::types::shared_types::{SCHEMA_ACCESS_DENIED_EXCEPTION, SCHEMA_CONFLICT_EXCEPTION};
use crate::ops::types::{AccessDeniedException, ConflictException};

/// The wire name of the refusal an unauthorized call reads — the `x-amzn-errortype` header,
/// the body's `Code` and the envelope's `Type` all report it — and the status its model
/// declares for it (`httpError 403`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The wire name of the refusal an admitted call with no subscription to work in reads, and
/// the status its model declares for it (`httpError 409`).
const CONFLICT_EXCEPTION: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The V2 OCSF FINDINGS plane: the operations an account that has not enabled the V2 service
/// is refused at authorization for, before the request is read for anything.
///
/// Held to the model by `every_gated_operation_is_the_model_s_own` (see the module docs for
/// the rule and the two exclusions).
pub const REFUSED_AS_UNAUTHORIZED: &[&str] = &[
    "BatchUpdateFindingsV2",
    "GetFindingStatisticsV2",
    "GetFindingsTrendsV2",
    "GetFindingsV2",
];

/// The V2 operations an account that has not enabled the V2 service is ADMITTED to, and whose
/// model declares the conflict shape the absent subscription is then reported as.
///
/// Held to the model by `every_gated_operation_is_the_model_s_own`.
pub const REPORTED_AS_A_CONFLICT: &[&str] = &[
    "CreateAutomationRuleV2",
    "ListAutomationRulesV2",
    "StartExportJobV2",
];

/// The operations whose IAM action is not their own name: the action the model's own
/// documentation says they authorize against.
///
/// Read off the model (see the module docs), never widened by hand: an operation absent from
/// this table authorizes against its own name.
const AUTHORIZED_ACTION: &[(&str, &str)] = &[
    ("BatchUpdateFindingsV2", "BatchUpdateFindings"),
    ("GetFindingStatisticsV2", "GetAdhocInsightResults"),
    ("GetFindingsV2", "GetFindings"),
];

/// The IAM action `operation` authorizes against, without this service's prefix.
#[must_use]
pub fn authorized_action(operation: &'static str) -> &'static str {
    AUTHORIZED_ACTION
        .iter()
        .find(|(named, _)| *named == operation)
        .map_or(operation, |(_, action)| *action)
}

/// What an account that has not enabled the V2 service reads from one operation of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precondition {
    /// The call is refused for WHO is asking: the modelled `AccessDeniedException`, naming the
    /// IAM action the operation authorizes against. Settled before the request is read for
    /// anything.
    Unauthorized(&'static str),
    /// The call is admitted, and the absent subscription reported as the modelled
    /// `ConflictException` — behind the request's own parameter checks, which an admitted call
    /// is read by first.
    Conflict,
}

/// What `operation` answers an account that has not enabled the V2 service, or `None` for an
/// operation this service serves whatever the subscription says.
///
/// Read once, where the operation is served, so a request pays no lookup.
#[must_use]
pub fn precondition_of(operation: &'static str) -> Option<Precondition> {
    if REFUSED_AS_UNAUTHORIZED.contains(&operation) {
        return Some(Precondition::Unauthorized(authorized_action(operation)));
    }
    REPORTED_AS_A_CONFLICT
        .contains(&operation)
        .then_some(Precondition::Conflict)
}

/// The principal a refusal names: the identity the credential this emulator publishes speaks
/// for, as `sts:GetCallerIdentity` reports it.
///
/// Read from the shared definition of that identity rather than restated here, so the
/// principal this service refuses in the name of is the one every other service of this
/// emulator names.
#[must_use]
pub fn caller_principal() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// How IAM words the refusal of a call `principal` may not perform: the principal and the
/// action, both of them the request's own — the principal the credential it presented speaks
/// for, the action the operation it addressed authorizes against.
///
/// No resource clause: the operations behind this gate address no resource of their own,
/// and IAM's sentence names one only where the request did.
///
/// The wording itself is the shared one every gate of this emulator refuses with
/// ([`::service_common::iam_authorization`], which holds this family in one place so two
/// services cannot word one decision differently); what this service supplies is the action
/// namespace its own actions are published under.
#[must_use]
pub fn not_authorized(principal: &str, action: &str) -> String {
    ::service_common::iam_authorization::not_authorized_to_perform_action(
        principal,
        &::service_common::iam_authorization::iam_action(crate::state::ARN_NAMESPACE, action),
    )
}

/// One operation of this service, served behind the decision above.
///
/// A call made from an account that HOLDS the subscription reaches the operation untouched,
/// and the modelled auth schemes stay the operation's own, so wrapping changes neither which
/// requests are served nor which schemes sign them.
pub struct Requiring<I, Eng> {
    /// What is served once the account holds the subscription — the operation itself, or the
    /// validation layer in front of it, depending on which side of the request's own parameter
    /// checks this decision is taken on (`crate::service`).
    inner: I,
    /// What this operation answers an account that holds none ([`precondition_of`]).
    precondition: Precondition,
    /// The shared engine, for the one thing the decision rests on: whether this account and
    /// Region hold a V2 subscription.
    engine: ::std::sync::Arc<Eng>,
    /// Whether the request breaks a constraint the operation's own model declares, for a
    /// decision taken BEHIND those checks — read through the same collecting walk the boundary
    /// refuses with ([`super::validation::breaks_a_modelled_constraint`], instantiated for the
    /// operation served where it is registered). `None` for a decision taken in FRONT of them,
    /// which asks nothing about the request at all.
    malformed: Option<Malformed>,
}

/// Whether a request breaks a constraint the served operation's own model declares, asked of
/// the collecting walk instantiated for that operation.
pub type Malformed = fn(&dyn Service, &RtRequest) -> bool;

impl<I, Eng> Requiring<I, Eng> {
    /// Serve `inner` behind the subscription, refusing a call from an account that holds none
    /// for WHO is asking — before the request is read for anything, because that is where
    /// authorization is settled.
    pub fn refusing_before_the_request_is_read(
        inner: I,
        action: &'static str,
        engine: ::std::sync::Arc<Eng>,
    ) -> Self {
        Self {
            inner,
            precondition: Precondition::Unauthorized(action),
            engine,
            malformed: None,
        }
    }

    /// Serve `inner` behind the subscription, reporting an absent one as the conflict its model
    /// declares — BEHIND the request's own parameter checks, so a request carrying a value
    /// outside a constraint the model declares is refused for THAT value whatever the account's
    /// subscription says. The classes the layer in front of this one leaves to the framework's
    /// own wording are refused by the framework inside the operation's own walk, which is
    /// behind this report, so a request `malformed` answers for is handed on untouched.
    pub fn reporting_behind_the_requests_own_checks(
        inner: I,
        engine: ::std::sync::Arc<Eng>,
        malformed: Malformed,
    ) -> Self {
        Self {
            inner,
            precondition: Precondition::Conflict,
            engine,
            malformed: Some(malformed),
        }
    }
}

impl<I: ErasedOperation, Eng: Send + Sync + 'static> ErasedOperation for Requiring<I, Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The refusal is computed in one call that reads, uses and drops both the store
        // guard and the codec, before the future is built: `&dyn ErasedServiceDefinition`
        // is not `Sync`, so holding it across an await would make this future non-`Send`.
        // It is also what keeps this gate a branch rather than one state machine per
        // operation it serves (`service_common::served_future`): a call it admits is served
        // by the future the operation behind it built.
        match self.refused(svc, req, ctx) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.inner.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}

impl<I, Eng: Send + Sync + 'static> Requiring<I, Eng> {
    /// This gate's answer to `req`, or `None` when the account holds the subscription — in
    /// which case what stands behind it is served and decides the rest.
    ///
    /// A store this service cannot reach decides NOTHING here: the operation behind the gate
    /// answers that as the server failure it is, rather than having a refusal invented for it.
    /// A refusal the request's own codec could not RENDER is still a refusal
    /// ([`unrendered_refusal`]): a rendering failure must never turn a call this gate refused
    /// into one it served.
    fn refused(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        // A decision taken behind the request's own parameter checks asks them first: a
        // request carrying a value outside a constraint the model declares is refused for THAT
        // value, so this report is reached only by a request the model admits.
        if self.malformed.is_some_and(|malformed| malformed(svc, req)) {
            return None;
        }
        // Everything past reaching the store is the same code for every operation this gate
        // serves, so it is ONE body rather than one per operation: only the reach into the
        // store names this service's engine type, and the answer is decided there
        // ([`refused_for_the_absent_subscription`]). A binary that links this crate carries
        // one gate, not one per operation of it.
        refused_for_the_absent_subscription(
            &crate::state::service_state(&*self.engine)?,
            self.precondition,
            svc,
            req,
            ctx,
        )
    }
}

/// What the gate answers a call whose account holds no V2 subscription, decided from the
/// store it reached: `None` when the account holds one — in which case what stands behind
/// the gate is served and decides the rest.
///
/// Not generic in anything: the operation served and the engine it was built from decide
/// nothing here, so this is one body for the whole service rather than a copy per operation
/// ([`Requiring::refused`] is what reaches the store and calls it).
fn refused_for_the_absent_subscription(
    state: &::engine::ServiceState<crate::state::ComAmazonawsSecurityhubSecurityhubapiserviceState>,
    precondition: Precondition,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    let key = crate::state::hub_key(ctx);
    if state.lock().hubs_v2.contains_key(&key) {
        return None;
    }
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it, so the refusal renders in the envelope and media type every other
    // failure of this service carries.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let rendered = match precondition {
        Precondition::Unauthorized(action) => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &AccessDeniedException {
                    message: Some(not_authorized(&caller_principal(), action)),
                    // The shape declares `Code` beside `Message`, and this service fills
                    // it with the exception's own name, as every other failure of it
                    // does.
                    code: Some(ACCESS_DENIED_EXCEPTION.to_string()),
                },
                ACCESS_DENIED_EXCEPTION,
            ),
            &SCHEMA_ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_STATUS,
        ),
        Precondition::Conflict => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &ConflictException {
                    message: Some(crate::state::hub_v2_not_enabled_message(&key.0)),
                    code: Some(CONFLICT_EXCEPTION.to_string()),
                },
                CONFLICT_EXCEPTION,
            ),
            &SCHEMA_CONFLICT_EXCEPTION,
            CONFLICT_EXCEPTION,
            CONFLICT_STATUS,
        ),
    };
    Some(rendered.unwrap_or_else(|_| unrendered_refusal(precondition)))
}

/// The refusal for a request whose codec could not write the error document: the status and
/// the exception this module answers with, carrying no body.
///
/// Reachable only for a codec that cannot write a structure of two strings, so it is the
/// unreachable arm rather than an answer this service expects to send — but it is what keeps
/// the decision from depending on the rendering: a caller the gate refused is refused
/// whatever the codec managed to write. Every value in it is a constant of this module, which
/// is why the status cannot be a value this emulator has to decide at runtime.
fn unrendered_refusal(precondition: Precondition) -> RtResponse {
    let (code, status) = match precondition {
        Precondition::Unauthorized(_) => (ACCESS_DENIED_EXCEPTION, ACCESS_DENIED_STATUS),
        Precondition::Conflict => (CONFLICT_EXCEPTION, CONFLICT_STATUS),
    };
    let mut response = RtResponse::new(
        StatusCode::try_from(status).expect("the status is a constant of this module"),
        SdkBody::empty(),
    );
    response.headers_mut().insert("x-amzn-errortype", code);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// The marker the model's documentation names an operation's IAM action with.
    const ACTION_ELEMENT: &str = "</code> in the <code>Action</code> element";

    /// The V2 operation that CREATES the subscription, so it cannot require one.
    const CREATING_THE_V2_SUBSCRIPTION: &str = "EnableSecurityHubV2";

    /// The V2 operation that reports this service's own published product catalog, which
    /// every caller reads — subscribed or not — to discover what it can enable.
    const REPORTING_THE_PUBLISHED_CATALOG: &str = "DescribeProductsV2";

    /// How a documented action name opens, with this service's prefix.
    const ACTION_OPENS: &str = "<code>securityhub:";

    /// The URI prefix the model binds the OCSF findings plane under: every operation that
    /// reads or writes the account's findings is bound beneath it, and no other operation is.
    const FINDINGS_PLANE: &str = "/findings";

    /// This model's shapes, as the JSON beside this crate declares them.
    fn modelled_shapes() -> ::serde_json::Map<String, ::serde_json::Value> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .clone()
    }

    /// The error shapes `shape` declares, by their own names.
    fn declared_errors(shape: &::serde_json::Value) -> Vec<String> {
        shape["errors"]
            .as_array()
            .map(|errors| {
                errors
                    .iter()
                    .filter_map(|error| error["target"].as_str())
                    .filter_map(|target| target.rsplit('#').next())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether `shape` is bound under the findings plane — the URI its `@http` trait declares.
    fn in_the_findings_plane(shape: &::serde_json::Value) -> bool {
        shape["traits"]["smithy.api#http"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .starts_with(FINDINGS_PLANE)
    }

    /// The IAM action `documentation` says the operation uses in the `Action` element of a
    /// policy statement, or `None` for documentation that names none.
    fn documented_action(documentation: &str) -> Option<String> {
        let stated = &documentation[..documentation.find(ACTION_ELEMENT)?];
        let opened = stated.rfind(ACTION_OPENS)? + ACTION_OPENS.len();
        Some(stated[opened..].to_string())
    }

    /// RULE: the set of operations behind this decision is the model's own — every V2
    /// operation whose model declares `AccessDeniedException` and no not-found shape, bar the
    /// call that creates the subscription and the published-catalog read — and each is refused
    /// in the class its own binding and error set state: the findings plane as unauthorized,
    /// the rest as the conflict where their model declares one.
    ///
    /// Read off the MODEL rather than from a second list written here, so an operation the
    /// model adds to either class fails here instead of silently being refused in the other
    /// one, or served to an account that never enabled the service.
    #[test]
    fn every_gated_operation_is_the_model_s_own() {
        let mut unauthorized: Vec<String> = Vec::new();
        let mut conflicted: Vec<String> = Vec::new();
        for (id, shape) in modelled_shapes() {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = id.rsplit('#').next().unwrap_or_default().to_string();
            if !operation.ends_with("V2")
                || operation == CREATING_THE_V2_SUBSCRIPTION
                || operation == REPORTING_THE_PUBLISHED_CATALOG
            {
                continue;
            }
            let declared = declared_errors(&shape);
            if !declared.iter().any(|error| error == ACCESS_DENIED_EXCEPTION)
                || declared
                    .iter()
                    .any(|error| error == "ResourceNotFoundException")
            {
                continue;
            }
            if in_the_findings_plane(&shape) {
                unauthorized.push(operation);
            } else if declared.iter().any(|error| error == CONFLICT_EXCEPTION) {
                conflicted.push(operation);
            }
        }
        for (case, expected, stated) in [
            (
                "the findings plane",
                &mut unauthorized,
                REFUSED_AS_UNAUTHORIZED,
            ),
            (
                "the operations declaring the conflict",
                &mut conflicted,
                REPORTED_AS_A_CONFLICT,
            ),
        ] {
            expected.sort();
            let mut gated: Vec<String> = stated
                .iter()
                .map(|operation| (*operation).to_string())
                .collect();
            gated.sort();
            assert_eq!(
                gated, *expected,
                "case {case}: expected the model's own set {expected:?}, got {gated:?}"
            );
        }
    }

    /// RULE: the action a refusal blames is the one the operation's own documentation says it
    /// authorizes against, and the operation's own name where the documentation names none.
    ///
    /// Read off the MODEL's documentation rather than from a second table written here, so an
    /// operation documented against another action fails here instead of silently blaming the
    /// wrong one.
    #[test]
    fn every_action_is_the_one_the_model_documents() {
        let shapes = modelled_shapes();
        let mut documented = 0usize;
        for operation in REFUSED_AS_UNAUTHORIZED {
            let shape = &shapes[&format!("com.amazonaws.securityhub#{operation}")];
            let documentation = shape["traits"]["smithy.api#documentation"]
                .as_str()
                .unwrap_or_default();
            let expected = match documented_action(documentation) {
                Some(action) => {
                    documented += 1;
                    action
                }
                None => (*operation).to_string(),
            };
            let actual = authorized_action(operation);
            assert_eq!(
                actual, expected,
                "case {operation}: its documentation names {expected:?} as its IAM action, \
                 got {actual:?}"
            );
        }
        assert!(
            documented > 1,
            "case the documented overrides: expected the operations the model documents an \
             action for, got {documented}"
        );
    }

    /// RULE: the sentence is IAM's own — the principal, the action, and nothing about what
    /// the request carried.
    ///
    /// The rows differ along what the rule generalises over: the operation addressed (so the
    /// action, including the two spellings an override produces), and the principal refused.
    #[test]
    fn the_refusal_names_the_principal_and_the_action() {
        let ambient = caller_principal();
        let session = format!(
            "arn:aws:sts::{}:assumed-role/probed/session",
            ::engine::emulator_account_id()
        );
        for principal in [ambient.as_str(), session.as_str()] {
            for operation in REFUSED_AS_UNAUTHORIZED {
                let action = authorized_action(operation);
                let actual = not_authorized(principal, action);
                assert_eq!(
                    actual,
                    format!("User: {principal} is not authorized to perform: securityhub:{action}"),
                    "case {operation} as {principal}: expected IAM's wording, got {actual:?}"
                );
                assert!(
                    !actual.contains("on resource"),
                    "case {operation}: these operations address no resource, so the sentence \
                     names none, got {actual:?}"
                );
            }
        }
    }

    /// RULE: which class an operation answers is read off the two sets above, and no operation
    /// is in both — an account with no subscription reads ONE refusal from one operation.
    #[test]
    fn every_gated_operation_answers_one_class() {
        for operation in REFUSED_AS_UNAUTHORIZED {
            assert_eq!(
                precondition_of(operation),
                Some(Precondition::Unauthorized(authorized_action(operation))),
                "case {operation}: the findings plane is refused as unauthorized"
            );
        }
        for operation in REPORTED_AS_A_CONFLICT {
            assert_eq!(
                precondition_of(operation),
                Some(Precondition::Conflict),
                "case {operation}: an admitted operation reports the absent subscription as \
                 the conflict its model declares"
            );
            assert!(
                !REFUSED_AS_UNAUTHORIZED.contains(operation),
                "case {operation}: no operation answers both classes"
            );
        }
        for operation in ["DescribeSecurityHubV2", "EnableSecurityHubV2", "GetFindings"] {
            assert_eq!(
                precondition_of(operation),
                None,
                "case {operation}: this operation stands behind no V2 subscription decision"
            );
        }
    }
}
