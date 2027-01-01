// SPDX-License-Identifier: CC0-1.0

//! This service's AUDIT leg: every control-plane call it serves — answered and REFUSED alike
//! — is a management event of `nova-act.amazonaws.com`, recorded in the account's shared
//! management-event log, which is the one store CloudTrail's `LookupEvents` reports and the
//! one each LOGGING trail of the call's Region is delivered a log file from. The calls of its
//! DATA plane are recorded from the same typed call by the same code and delivered to a
//! different reader ([`super::data_events`]).
//!
//! Every control-plane API call of an account is a management event — event history holds
//! the management calls of every service whether or not a trail exists, read-only calls
//! included — which makes the recording a property of SERVING a call and not of any one
//! operation. So it is not written per handler: an operation that records its own call
//! records the same facts as its neighbour, and an operation nobody remembered to edit
//! records nothing at all. The shared wrapper ([`service_common::audited_operation`]) is
//! handed the deserialized input before the handler runs, the handler's own `Result` after,
//! and the rendered response last; this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), CloudTrail's `<endpointPrefix>.amazonaws.com`
//!   form over this model's own endpoint prefix (`smithy_query(query="service_info")` ->
//!   `awsService.endpointPrefix: nova-act`);
//! * the Region the call was signed for and the account it was served for;
//! * the request and response members whose values its records WITHHOLD, which this model
//!   marks `@sensitive` ([`SENSITIVE_MEMBERS`]);
//! * the session a call's temporary credential belongs to, so a call made with a role
//!   session is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it, and which CLASS of event CloudTrail
//!   records each one's calls as — the two facts a record cannot read off a request, so both
//!   are stated per operation in [`audited_table`]; and
//! * the resource a DATA event acted on, which is what a trail's selectors admit such a
//!   record by ([`super::data_events`]).
//!
//! Every request this service claims for a modelled operation reaches that table: it is the
//! routing table the service's entry resolves every modelled operation from
//! ([`service_common::audited_operation::AuditedDefinition`]), which is also what the
//! authorization gate in front of each operation delegates to, so no modelled request can be
//! served by a path that records nothing.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served. Neither is a request refused before any handler ran — a body that does not
//! deserialize, a member outside a modelled constraint — which is answered without the typed
//! call a record is built from ever happening.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and
//! by age, the window `LookupEvents` serves — so a caller looping on any call of this
//! service cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries.
///
/// CloudTrail's `<endpointPrefix>.amazonaws.com` form over the prefix this model states:
/// `smithy_query(query="service_info")` reports `awsService.endpointPrefix: nova-act`.
pub const EVENT_SOURCE: &str = "nova-act.amazonaws.com";

/// The members this service's records carry the redaction literal for instead of the value
/// the caller sent or the answer carried: every member whose target this model marks
/// `@sensitive`, wherever that name occurs.
///
/// From the model itself (`smithy_query(query="operation", …)` /
/// `smithy_query(query="shape", …)`): an act's `task` (`Task`), a workflow definition's and a
/// tool specification's `description` (`WorkflowDescription`, `ToolDescription`), the
/// `inputSchema` of a tool specification (`ToolInputSchema`), the `input` of a tool call
/// (`SensitiveDocument`), the `content` of a tool-call result (`CallResultContent`) and the
/// `message` of an act's error (`SensitiveString`). The set holds MODELLED member names, so
/// it answers for every operation and every nested shape carrying a member of that name —
/// the value a create sends and the value a read answers alike.
pub const SENSITIVE_MEMBERS: &[&str] = &[
    "task",
    "description",
    "inputSchema",
    "input",
    "content",
    "message",
];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct NovaActAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> NovaActAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading (`service_common::on_behalf_of_calls::management_event_log`), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for NovaActAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition,
            // so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's. The
        // guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a definition, a run, a session and an act each live in the
        // Region their create was signed for, so a record belongs to that same Region.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn resources(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Vec<::service_common::management_events::AuditedResource> {
        // A MANAGEMENT call of this service names NO resource: the pairs CloudTrail reports
        // in an event's `Resources` name a resource by ARN, and a record naming a resource
        // nothing resolved would be reported to a lookup by `ResourceName` as fact — so such
        // a record carries the call, its parameters and its outcome, and no resource list. A
        // DATA event names the workflow run whose contents it acted on, because that is what
        // a trail's selector admits the record by ([`super::data_events`], which answers both
        // halves).
        super::data_events::data_event_resources(
            &*self.engine,
            operation,
            request_parameters,
            region,
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")`), which is the same value
/// the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists, one per
/// file in `src/ops/` — because the recording is the SERVICE's and not one operation's, and
/// because this table is what the service routes every modelled request through; the suite
/// below reads the operation names off the model, so an operation missing from this list
/// fails there rather than silently answering a call nothing records.
///
/// The kind per row is the operation's own documented semantics, which is the event's
/// `readOnly`: `reports` for the readers the model marks `@readonly` (`Get*`, `List*`), which
/// answer what the account holds and change none of it; `mutates` for every operation that
/// creates, deletes or advances something the account then holds — `InvokeActStep` included,
/// because it records the step it was handed and answers the calls that follow it.
///
/// The CLASS per row is CloudTrail's own: administering the account's resources — the
/// lifecycle of a workflow definition and of a workflow run — and enumerating what they hold
/// are MANAGEMENT events, recorded in event history where `LookupEvents` reports them, while
/// the calls that write into the CONTENTS of one workflow run (its sessions and the acts they
/// drive) are DATA events: recorded in no event history and delivered only into the bucket of
/// a trail whose selectors admit them ([`super::data_events`], which states that set once and
/// is what this table reads it from).
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(NovaActAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    macro_rules! audited {
        ($($kind:ident : $module:ident :: $operation:ident),* $(,)?) => {
            $(
                table.$kind(crate::ops::$module::$operation::<Eng>::new(
                    ::std::sync::Arc::clone(engine),
                ));
            )*
        };
    }
    audited!(
        mutates: create_workflow_definition::CreateWorkflowDefinition,
        mutates: delete_workflow_definition::DeleteWorkflowDefinition,
        mutates: create_workflow_run::CreateWorkflowRun,
        mutates: update_workflow_run::UpdateWorkflowRun,
        mutates: delete_workflow_run::DeleteWorkflowRun,
        reports: get_workflow_definition::GetWorkflowDefinition,
        reports: get_workflow_run::GetWorkflowRun,
        reports: list_acts::ListActs,
        reports: list_models::ListModels,
        reports: list_sessions::ListSessions,
        reports: list_workflow_definitions::ListWorkflowDefinitions,
        reports: list_workflow_runs::ListWorkflowRuns,
    );
    // This service's DATA plane: the calls that write into the contents of one workflow run —
    // the sessions it holds and the acts those sessions drive — which CloudTrail records as
    // data events of that run rather than as management events of the account. The read/write
    // kind is the call's own, exactly as above; what differs is where the record goes (see
    // [`super::data_events`]).
    let data_events = Arc::new(super::data_events::WorkflowRunDataEvents::new(Arc::clone(
        engine,
    )));
    macro_rules! data_plane {
        ($($kind:ident : $module:ident :: $operation:ident),* $(,)?) => {
            $(
                table.serves_data_event(
                    crate::ops::$module::$operation::<Eng>::new(::std::sync::Arc::clone(engine)),
                    CallKind::$kind,
                    &data_events,
                );
            )*
        };
    }
    data_plane!(
        Mutating: create_session::CreateSession,
        Mutating: create_act::CreateAct,
        Mutating: update_act::UpdateAct,
        Mutating: invoke_act_step::InvokeActStep,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::audited_table;
    use std::sync::Arc;

    /// Every operation the service shape BINDS, read off this service's own Smithy model
    /// rather than written out here, so the enumeration above cannot drift from the model:
    /// an operation left out of it fails this test instead of silently being served by a
    /// path that records nothing.
    ///
    /// This model binds its operations through RESOURCE lifecycles as well as through the
    /// service's own `operations` list, so both are walked.
    fn modelled_operations() -> Vec<String> {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-novaact-amazonnovaagentsdataplane.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&text).expect("a Smithy JSON AST model");
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let mut bound: Vec<String> = Vec::new();
        for shape in shapes.values() {
            if shape["type"] != "service" && shape["type"] != "resource" {
                continue;
            }
            // A service lists `operations`; a resource lists its lifecycle bindings beside
            // its own `operations`.
            let lifecycles = ["create", "read", "update", "delete", "list"]
                .into_iter()
                .filter_map(|lifecycle| shape[lifecycle]["target"].as_str())
                .map(::std::string::ToString::to_string);
            let listed = shape["operations"]
                .as_array()
                .map(|bound| {
                    bound
                        .iter()
                        .filter_map(|entry| entry["target"].as_str())
                        .map(::std::string::ToString::to_string)
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default();
            for target in lifecycles.chain(listed) {
                // The routing key the protocol resolves is the operation's shape NAME, the
                // last segment of its shape id.
                if let Some(name) = target.split('#').next_back() {
                    bound.push(name.to_string());
                }
            }
        }
        bound.sort();
        bound.dedup();
        bound
    }

    /// RULE over the whole surface: every operation this service models is served through
    /// the AUDITED table, under the key the protocol resolves — its modelled operation name
    /// — so every call of this service is recorded, and nothing else is filed there.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let table = audited_table(&Arc::new(()));
        let modelled = modelled_operations();
        assert_eq!(
            modelled.len(),
            16,
            "expected the model to bind this service's whole surface, got {modelled:?}"
        );
        for name in &modelled {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served through the audited \
                 table, so its calls are recorded"
            );
        }
        for name in ["Nonesuch", "GetWorkflowDefinitions", "DeleteSession"] {
            assert!(
                table.get(name).is_none(),
                "case {name:?}: expected no row for a name this service does not model"
            );
        }
    }
}
