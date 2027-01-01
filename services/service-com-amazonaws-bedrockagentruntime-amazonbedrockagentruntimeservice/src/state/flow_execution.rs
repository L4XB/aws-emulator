// SPDX-License-Identifier: CC0-1.0

//! The FLOW EXECUTION this plane owns: the asynchronous run of a flow a caller starts, and
//! the status machine `GetFlowExecution` reports and `StopFlowExecution` moves.
//!
//! A flow, its versions and its aliases belong to the Bedrock Agent build-time plane
//! ([`super::flow_invocation`]); the EXECUTION is this plane's own resource, so this module
//! holds what one is and how it is addressed:
//!
//! * an execution is identified inside the flow alias it runs on, by the
//!   `flowExecutionName` the caller supplied or the one this service minted for it, so the
//!   store is keyed by the triple ([`FlowExecutionKey`]) and the same name on two aliases is
//!   two executions;
//! * `executionIdentifier` admits either that name or the execution's whole ARN
//!   (`smithy_query(query="operation",operation="GetFlowExecution")` -> the member's
//!   pattern), so every execution-scoped operation resolves its label through the ONE helper
//!   [`addressed_execution_name`] and they cannot disagree about what an identifier names —
//!   nor about which identifiers are a REQUEST fault rather than a missing execution;
//! * the refusals the lookup and the status machine produce are worded here too
//!   ([`execution_not_found`], [`execution_name_in_use`], [`execution_not_running`]), for the
//!   reason the parent module states: one sentence per rule rather than one per operation.
//!
//! ## The status the clock owes
//!
//! A started execution is `Running`, and the run the start computed is due to finish
//! [`FLOW_EXECUTION_SPAN`] later: `materialise_due_transitions` is what moves it to the
//! status that run came to ([`FlowExecution::completes_as`]), a write owed at that instant
//! whether or not anybody calls, so a REPORTING operation may make it. The span is never
//! zero, so a caller acting straight after the start still sees the execution `Running` and
//! can stop it.
//!
//! A run whose path leaves the flow's input node for a node kind nothing in this emulator
//! performs the work of comes to `Failed`, carrying the sentence saying which node it could
//! compute no value for: NOTHING RAN THAT NODE, so the execution reports the failure that
//! is, and never a `Succeeded` with a value nothing produced.
//!
//! `TimedOut` is modelled and understood here, but no code path mints it: the 24 hours an
//! execution may run for are longer than any run here stays `Running`, so there is no
//! instant at which the clock owes it.

use std::time::{Duration, SystemTime};

use ::aws_smithy_types::DateTime;

use ::service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state as agent_state;

use crate::ops::types::{ConflictException, ResourceNotFoundException, ValidationException};

use super::ComAmazonawsBedrockagentruntimeAmazonbedrockagentruntimeserviceState as ServiceState;

/// How long after the start the run the start computed is due to finish, which is when the
/// clock owes `Running` -> `Succeeded`.
///
/// The span this emulator gives a transition its clock owes, the same one the flow plane's
/// own preparation takes (`agent_state::FLOW_PREPARATION_SPAN`): non-zero, so a caller acting
/// straight after the start still sees the execution `Running` and can stop it, and well
/// under the settling time a client gives the operation, so a script that starts an execution
/// and polls for its outcome reads a TERMINAL status inside its own wait. It is deliberately
/// shorter than the few seconds a PROVISIONING transition takes here: the outcome of the run
/// was computed when the start resolved it, so what this span models is the reporting of that
/// outcome rather than work still being done. It is NOT the 24 hours the model documents an
/// execution times out after: that is the bound on a run nothing here keeps running, not the
/// length of one.
pub const FLOW_EXECUTION_SPAN: Duration = Duration::from_millis(500);

/// The most executions this emulator holds at once, over every flow alias.
///
/// A resource guard, not an AWS quota: the store has no TTL and nothing removes an
/// execution, so this is where unbounded growth is refused (with the modelled
/// `ServiceQuotaExceededException`) rather than allocated. It matches the bound this
/// service's other growable collections take (`super::MAX_SESSIONS`).
pub const MAX_FLOW_EXECUTIONS: usize = 1_000;

/// The status of one execution, as the modelled `FlowExecutionStatus` declares it
/// (`smithy_query(query="shape",shape="FlowExecutionStatus")` -> Running, Succeeded,
/// Failed, TimedOut, Aborted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowExecutionStatus {
    Running,
    Succeeded,
    Failed,
    TimedOut,
    Aborted,
}

impl FlowExecutionStatus {
    /// The value this status serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Succeeded => "Succeeded",
            Self::Failed => "Failed",
            Self::TimedOut => "TimedOut",
            Self::Aborted => "Aborted",
        }
    }

    /// Whether the execution has finished: a terminal execution never moves again, which is
    /// what a stop of one is refused against.
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// What identifies one execution: the flow and the alias it runs on, and its own name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FlowExecutionKey {
    pub flow_id: String,
    pub alias_id: String,
    pub name: String,
}

/// The input one execution was started with, as the request carried it: the node the input
/// addressed, the output of that node it entered on, and the document itself.
///
/// Compared whole, so two starts carry the same input only when they enter the same flow at
/// the same place with the same document.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutionInput {
    pub node_name: String,
    pub node_output_name: Option<String>,
    pub document: ::aws_smithy_types::Document,
}

/// One started execution of a flow.
#[derive(Debug)]
pub struct FlowExecution {
    /// The `flowExecutionName` this execution is identified by inside its alias: the one
    /// the caller supplied, else the one this service minted for it.
    pub name: String,
    /// The ARN [`execution_arn`] minted for it, which is what the start reported and every
    /// read hands back.
    pub execution_arn: String,
    /// The flow this execution runs, as the build-time plane identifies it.
    pub flow_id: String,
    /// The alias of that flow the execution was started on.
    pub alias_id: String,
    /// The flow version the alias routed to AT THE START, so an alias repointed afterwards
    /// does not change what this execution ran.
    pub flow_version: String,
    /// The input this execution was started with: the node the request addressed and the
    /// document it carried. A second start under a name this alias already holds compares its
    /// own input to this one, which is what the conflict it is refused with is worded by
    /// ([`execution_name_in_use`]).
    pub input: ExecutionInput,
    /// The flow metadata and definition that version packaged AT THE START
    /// ([`super::flow_snapshot::FlowSnapshot`]), which is what
    /// `GetExecutionFlowSnapshot` reports: a flow edited after the start does not move it,
    /// because the copy was taken when the start resolved the run.
    pub snapshot: super::flow_snapshot::FlowSnapshot,
    pub started_at: DateTime,
    /// The instant the run is due to finish, stored rather than waited for: see the module
    /// docs.
    pub completes_at: SystemTime,
    /// The status the run the start computed came to, which is the status this execution
    /// reaches at [`FlowExecution::completes_at`]: `Succeeded` for a run that delivered the
    /// flow's outputs, `Failed` for one whose path reached a node nothing here computes a
    /// value for.
    pub completes_as: FlowExecutionStatus,
    /// The sentence saying what the run could compute no value for, set for a run that comes
    /// to `Failed` and only then. It is what the read of a failed execution reports as the
    /// error of its run.
    pub failure: Option<String>,
    /// The trace of the run the start made: where its input entered the flow, which field of
    /// which node each value left by and arrived at, and the node a failed run is about.
    /// `ListFlowExecutionEvents` composes the events of this execution from it
    /// ([`super::flow_execution_event`]), so every event it reports is a step this run really
    /// took through the stored flow.
    pub trace: super::flow_invocation::FlowRunTrace,
    pub status: FlowExecutionStatus,
    /// Set when the execution reached a terminal status, and only then — the member is
    /// "only populated when the execution has completed, failed, timed out, or been
    /// aborted" (`smithy_query(query="doc",shape="GetFlowExecutionResponse",member="endedAt")`).
    pub ended_at: Option<DateTime>,
    /// Position in this service's global store order, as [`super::InvocationStepRecord::order`].
    pub order: u64,
}

/// Move every execution whose run the clock has already finished to the status that run came
/// to.
///
/// Owed at [`FlowExecution::completes_at`] whether or not anybody calls, so every operation
/// that reads or writes this store materialises it first and no caller can observe an
/// execution still `Running` past its own due instant. `endedAt` is that due instant and not
/// the instant of the call that noticed it, so two readers report the same end.
pub fn materialise_due_transitions(store: &mut ServiceState, now: SystemTime) {
    for execution in store.flow_executions.values_mut() {
        if execution.status == FlowExecutionStatus::Running && execution.completes_at <= now {
            execution.status = execution.completes_as;
            execution.ended_at = Some(DateTime::from(execution.completes_at));
        }
    }
}

/// The ARN of the execution `name` of `alias_id` on `flow_id`, in `region`.
///
/// The form is the one the modelled `FlowExecutionIdentifier` spells
/// (`arn:aws:bedrock:<region>:<account>:flow/<flowId>/alias/<aliasId>/execution/<name>`),
/// built through the ONE ARN constructor this tree has so the partition and the account are
/// the ones this emulator mints everywhere.
pub fn execution_arn(region: &str, flow_id: &str, alias_id: &str, name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("flow/{flow_id}/alias/{alias_id}/execution/{name}"),
    )
}

/// The three ids one flow-execution ARN names: the flow and the alias the execution runs on,
/// and the execution's own name.
///
/// Held as borrows into the identifier that was read, so resolving one allocates nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedExecution<'a> {
    pub flow_id: &'a str,
    pub alias_id: &'a str,
    pub name: &'a str,
}

/// Whether `identifier` was supplied in the ARN form the modelled `FlowExecutionIdentifier`
/// admits beside the bare `flowExecutionName`.
///
/// The `arn:` prefix is what tells the two forms apart: the bare form is
/// `^[a-zA-Z0-9-]{1,36}$`, which carries no colon at all, so a value that starts one is being
/// offered as an ARN and is read as nothing else.
#[must_use]
pub fn is_arn_form(identifier: &str) -> bool {
    identifier.starts_with("arn:")
}

/// The flow, the alias and the execution an `executionIdentifier` in ARN form names, for an
/// ARN this emulator could itself have minted ([`execution_arn`]) for a caller acting in
/// `region`.
///
/// What makes one mintable: the partition, the namespace, the Region and the account of an ARN
/// this emulator itself mints there — decided by the ONE place check this plane's flow surface
/// reads every caller-supplied ARN with ([`super::flow_invocation::names_this_place`]), the
/// same one `placement` gives the `flowIdentifier` and `flowAliasIdentifier` labels beside it,
/// so one request's three identifiers are read against one notion of where a resource is — and
/// a resource field spelling exactly `flow/<flowId>/alias/<aliasId>/execution/<name>`.
/// Anything else — another partition's, Region's, namespace's or account's ARN, a resource
/// field of another grammar, an empty segment — is no flow-execution ARN of this place and
/// names nothing here.
#[must_use]
pub fn named_execution<'a>(identifier: &'a str, region: &str) -> Option<NamedExecution<'a>> {
    if !super::flow_invocation::names_this_place(
        identifier,
        ::engine::emulator_account_id(),
        region,
    ) {
        return None;
    }
    let named = ::service_common::arn::parse(identifier)?;
    let mut segments = named.resource.split('/');
    let (
        Some("flow"),
        Some(flow_id),
        Some("alias"),
        Some(alias_id),
        Some("execution"),
        Some(name),
        None,
    ) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    )
    else {
        return None;
    };
    (!flow_id.is_empty() && !alias_id.is_empty() && !name.is_empty()).then_some(NamedExecution {
        flow_id,
        alias_id,
        name,
    })
}

/// The modelled `ValidationException` (HTTP 400) an execution-scoped operation answers when
/// its `executionIdentifier` was offered in ARN form but is no flow-execution ARN of the place
/// the request addresses.
///
/// An ARN form that this place could not have minted, or that does not name the flow and the
/// alias the path addresses, is a malformed REQUEST and not an absent resource: the caller has
/// to repair the identifier it sent, which no amount of creating executions would do, so it is
/// told the identifier is wrong rather than handed the not-found a client retries. Fixed text
/// for this class, as AWS words it, with nothing interpolated.
pub fn invalid_execution_arn() -> ValidationException {
    ValidationException {
        message: Some("Invalid flow execution arn provided in the request".to_string()),
    }
}

/// The `flowExecutionName` the three identifiers of one request address, or the modelled
/// `ValidationException` (HTTP 400) saying why they address no execution of this place.
///
/// Decided on the REQUEST alone — the three labels and the Region the caller acts in — so an
/// execution-scoped operation answers it before it resolves any resource, the way this plane
/// decides every other request-level rule. Nothing about the flow, the alias or the execution
/// store is read: whether the flow exists, and whether an execution of that name was ever
/// started, is what the resolution and the store answer AFTERWARDS, each with its own
/// not-found.
///
/// What such a request has to carry is the three ids ONE flow execution is addressed by, the
/// ids its ARN is spelled from ([`execution_arn`]):
///
/// * `flowIdentifier` and `flowAliasIdentifier` each name a flow and an alias — in either form
///   their own shapes admit, the bare id or the resource's ARN. A value that is neither names
///   no flow or alias at all, so no flow execution has an ARN spelled from it, however long
///   the member's own `@length` lets that value be;
/// * `executionIdentifier` in ARN form carries all three ids itself, so one that does not name
///   what the two labels name is a request whose identifiers contradict each other; the bare
///   `flowExecutionName` form carries none of them and names the execution of that name on the
///   alias the path addressed.
///
/// Each of those is a malformed REQUEST rather than a missing execution, and is answered with
/// the sentence AWS words it by: the alias pair when the path names one alias of this plane
/// and the ARN another ([`alias_mismatch`]), and the malformed-ARN sentence for every other
/// way the three fail to name one execution ([`invalid_execution_arn`]).
pub fn addressed_execution_name<'a>(
    identifier: &'a str,
    flow_identifier: &str,
    alias_identifier: &str,
    region: &str,
) -> Result<&'a str, ValidationException> {
    // The flow and the alias the PATH addresses, read off its own labels the way the plane
    // that owns a flow reads them.
    let (Some(addressed_flow), Some((_, addressed_alias))) = (
        agent_state::flow_id_from_identifier(flow_identifier),
        agent_state::flow_alias_from_identifier(alias_identifier),
    ) else {
        return Err(invalid_execution_arn());
    };
    if !is_arn_form(identifier) {
        return Ok(identifier);
    }
    let Some(named) = named_execution(identifier, region) else {
        return Err(invalid_execution_arn());
    };
    if named.alias_id != addressed_alias {
        return Err(alias_mismatch());
    }
    if named.flow_id != addressed_flow {
        return Err(invalid_execution_arn());
    }
    Ok(named.name)
}

/// The modelled `ResourceNotFoundException` (HTTP 404) an execution-scoped operation answers
/// when its `executionIdentifier` names no execution of the alias it addressed.
///
/// Fixed text for this class, as AWS words it, stated through the ONE frame this plane's flow
/// surface words every unresolved resource with ([`super::flow_resource_not_found`]): the
/// sentence names the TYPE of resource that could not be resolved and nothing else — neither
/// the identifier the caller submitted nor the flow or alias it was addressed through, either
/// of which may be the reason nothing resolved.
pub fn execution_not_found() -> ResourceNotFoundException {
    super::flow_resource_not_found(EXECUTION_RESOURCE_TYPE)
}

/// The resource type [`execution_not_found`] names, spelled as the model spells the resource
/// a flow execution is (`FlowExecution`).
const EXECUTION_RESOURCE_TYPE: &str = "FlowExecution";

/// The modelled `ConflictException` (HTTP 409) a start answers when the alias already holds
/// an execution of that name: a `flowExecutionName` is "the unique name for the flow
/// execution" (`smithy_query(query="doc",shape="StartFlowExecutionRequest",member="flowExecutionName")`),
/// so a second start under a name in use conflicts with the execution holding it rather than
/// displacing it.
///
/// AWS words the conflict by whether the submitted input MATCHES the input the existing
/// execution was started with: a caller that re-submitted the same request is told only that
/// the execution already exists, while one that submitted different data under a name already
/// in use is told that too — which is what lets a client tell an idempotent re-submission from
/// a genuine name collision. The only variable part of either sentence is the execution the
/// name already names.
pub fn execution_name_in_use(name: &str, same_input: bool) -> ConflictException {
    ConflictException {
        message: Some(if same_input {
            format!(
                "Couldn't perform StartFlowExecution operation because there already exists \
                 an execution with id {name}."
            )
        } else {
            format!(
                "Couldn't perform StartFlowExecution operation because there already exists \
                 execution with id {name} and the existing execution's input doesn't match \
                 the input provided in the current request."
            )
        }),
    }
}

/// The modelled `ValidationException` (HTTP 400) an execution-scoped operation answers when
/// the `executionIdentifier` it was given is an execution ARN whose `/alias/<id>` segment
/// names an alias OTHER than the one `flowAliasIdentifier` addresses.
///
/// The two identifiers disagree about which alias the execution belongs to, which is a fault
/// in the request rather than a missing execution: an ARN names one execution of one alias, so
/// a caller that pairs it with another alias is told the two do not match and can correct the
/// one it meant. Fixed text for this class, as AWS words it, with nothing interpolated.
pub fn alias_mismatch() -> ValidationException {
    ValidationException {
        message: Some(
            "The Flow Alias Id in the FlowAliasIdentifier does not match the Flow Alias Id in \
             the FlowExecutionIdentifier. Please confirm the Flow Alias Ids match when using \
             an Arn for the FlowExecutionIdentifier."
                .to_string(),
        ),
    }
}

/// The modelled `ConflictException` (HTTP 409) a stop answers for an execution that has
/// already finished: a terminal execution never moves again, so there is no run left to
/// stop.
///
/// Fixed text for this class, as AWS words it, with two variable parts read from the
/// execution itself: the name it is identified by and the terminal status it already stands
/// in — which is what tells the caller its stop arrived too late rather than being wrong.
pub fn execution_not_running(name: &str, status: FlowExecutionStatus) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Flow execution {name} is in {} status and cannot be aborted.",
            status.as_wire()
        )),
    }
}
