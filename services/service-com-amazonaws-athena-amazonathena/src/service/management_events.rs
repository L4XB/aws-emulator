// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `athena.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it.
//!
//! Every control-plane call of an account is a management event, which makes the recording a
//! property of SERVING a call and not of any one operation — so it is not written per
//! handler. The shared wrapper ([`service_common::audited_operation`]) is handed the
//! deserialized input before the handler runs and the handler's own `Result` after, and this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was served in and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it;
//! * the members its records never carry in the clear, and the mask they carry instead
//!   ([`SENSITIVE_MEMBERS`], [`RECORDED_MASK`]);
//! * how its control plane classifies a refusal for CloudTrail
//!   ([`AuditedService::recorded_refusal`]);
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service serves reaches that table, because it is the routing table this
//! service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside the two wrappers
//! `crate::service` builds its entry from) — so no request can be served by a path that
//! records nothing, in either wire form this service answers.
//!
//! A refused call is recorded as fully as a served one, under the class its own control plane
//! hands CloudTrail and with the sentence the caller was answered with as its `errorMessage`.
//! The one thing WHERE the refusal was decided changes is the parameters: a call this
//! service's permission check stopped was never dispatched, so its record states that a
//! principal asked for an action it may not perform and nothing the refused request held
//! ([`AuditedService::stopped_before_dispatch`]). Every other refusal — an idempotency
//! conflict, a submission with nowhere to write its results, a resource that is not there —
//! was answered by a dispatched call, so its record carries what that call was dispatched
//! with.
//!
//! Two kinds of answer are NOT records, both for the shared wrapper's own reason — event
//! history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call the scaffold refused as not implemented (answered 501), which reached no handler;
//! * a request the framework refused before any handler ran — a body that does not
//!   deserialize, or a member outside a modelled constraint, which this service answers in its
//!   own `InvalidRequestException` ([`crate::service::input_validation`]) without the typed
//!   call a record is built from ever happening.
//!
//! The ADDRESSES this service publishes — a session's notebook editor and a session's
//! connection endpoint — are not in the table and must not be: a fetch of one carries no AWS
//! credential and names no modelled operation, so it is no API call of this account. Each is
//! served by the seam `crate::service` routes it to, outside this table.

use std::sync::Arc;

use service_common::audited_operation::{AuditedRefusal, AuditedService, AuditedTable};
use service_common::management_events::{
    ManagementEventLog, RecordedSession, ServedApiCall, WithheldFromRecord,
};
use service_common::on_behalf_of_calls::{management_event_log, session_audit_directory};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable,
    PreDispatchProtocol, Service,
};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, which is the one the model itself
/// states for it (`smithy_query(query="service_info")` ->
/// `awsService.cloudTrailEventSource: athena.amazonaws.com`).
pub const EVENT_SOURCE: &str = "athena.amazonaws.com";

/// The literal this service's records carry in place of a value they withhold.
///
/// Not CloudTrail's own `HIDDEN_DUE_TO_SECURITY_REASONS`: Athena's event history spells the
/// mask its own way, which the statement text a submission carries is recorded behind. A
/// reader of this account's Athena records reads that literal, so it is stated once here and
/// used for every member these records withhold.
pub const RECORDED_MASK: &str = "***OMITTED***";

/// The request and response members this service's records carry [`RECORDED_MASK`] in place
/// of, rather than the value the call carried.
///
/// The set is by member NAME, so it holds for every operation that carries a member of that
/// name — the statement text a submission carries and the same text on a named query are both
/// withheld.
///
/// * `QueryString` is the SQL a caller submitted. A statement is written by the caller and
///   names, and can embed, the account's own data, so a record states that a query was
///   submitted without stating the query. The member is not one the model marks — which
///   members a record withholds is CloudTrail's own choice per API rather than the model's.
/// * `AuthToken` is the one member name this service's model DOES declare `@sensitive`
///   (`smithy_query(query="shape",shape="CreatePresignedNotebookUrlResponse,SessionEndpointAuthToken")`
///   reports `CreatePresignedNotebookUrlResponse$AuthToken` as `"sensitive": true` and
///   `GetSessionEndpointResponse$AuthToken` targets the sensitive `SessionEndpointAuthToken`).
/// * `NotebookUrl` is withheld for that same value: the address `CreatePresignedNotebookUrl`
///   hands back CARRIES that token in its query string
///   ([`crate::service::notebook_editor`]), so a record holding it in the clear would hold the
///   very credential the member beside it is withheld for.
///
/// MASKED rather than omitted: that a call submitted a statement, or handed out a token, is
/// part of the record of the call, so the member stays in the document with the mask as its
/// value.
pub const SENSITIVE_MEMBERS: &[&str] = &["QueryString", "AuthToken", "NotebookUrl"];

/// The `errorCode` a record of a call this service's PERMISSION CHECK refused carries.
///
/// Such a call is reported under the code the denial itself carries — the one AWS answers an
/// unauthorized caller of any service under — rather than under the name of the exception
/// shape the caller was answered with ([`crate::scaffolded::ACCESS_DENIED_EXCEPTION`]): what
/// the record states is that a principal asked for an action it may not perform, which is not
/// a fault of this API. A failure a HANDLER of this service reached of its own keeps that
/// shape's name, whatever its status, because such a call was dispatched.
pub const RECORDED_ACCESS_DENIED_CODE: &str = "AccessDenied";

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads — so it is generic over the engine type exactly as the service is.
#[derive(Debug)]
pub struct AthenaAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> AthenaAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for AthenaAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in the log by definition, so it
            // leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session: the shared store the minting service wrote it to.
        session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every other part of
        // this service reads it (`crate::state::authorization::region_from_request`): Athena
        // is regional, and a workgroup, a query execution and a session each exist only in
        // the Region they were made in.
        crate::state::authorization::region_from_request(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn withheld_from(&self, operation: &str) -> WithheldFromRecord<'static> {
        // The same set for every operation — each member name means the same thing wherever
        // this model carries it — behind this service's own mask ([`RECORDED_MASK`]).
        let _ = operation;
        WithheldFromRecord {
            redacted: SENSITIVE_MEMBERS,
            omitted: &[],
            redacted_as: Some(RECORDED_MASK),
        }
    }

    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        // A call this service's PERMISSION CHECK refused is classified as the denial it is
        // ([`RECORDED_ACCESS_DENIED_CODE`]); every other refusal's CLASS is propagated
        // unchanged — this control plane hands CloudTrail the fault shape it answered, as
        // almost every service does.
        //
        // What is restated either way is the SENTENCE: a record's `errorMessage` is the one
        // the caller read, and the refusal type this service states its own refusals through
        // renders the class BESIDE the shape name in its `Display`
        // ([`crate::scaffolded::AthenaRefusal`]), which the shared reader cannot strip
        // because it strips the shape name alone.
        let code = match refusal.error_code {
            crate::scaffolded::ACCESS_DENIED_EXCEPTION => RECORDED_ACCESS_DENIED_CODE,
            stated => stated,
        };
        (
            code.to_string(),
            answered_sentence(refusal.error_code, refusal.error_message).to_string(),
        )
    }

    fn stopped_before_dispatch(
        &self,
        operation: &str,
        shape_name: &str,
        http_status: u16,
    ) -> bool {
        // The ONE refusal this service decides BEFORE the operation acts on the request:
        // every handler that addresses an IAM resource of this service judges the caller
        // against that resource's ARN as the first thing it does, before the store is read
        // or written (`crate::state::authorization::authorize`), and answers its own
        // `AccessDeniedException` for it. So such a call was never dispatched, and its
        // record carries no `requestParameters`: what it states is that a principal asked
        // for an action it may not perform, not what the refused request held. No handler of
        // this service raises that shape for anything else, so the shape name alone decides
        // it — and a refusal of any OTHER shape, whatever its status, is a dispatched call.
        let _ = (operation, http_status);
        shape_name == crate::scaffolded::ACCESS_DENIED_EXCEPTION
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and the identifier most calls of this
    // service carry is one Athena MINTED (a query execution id, a session id, a notebook id)
    // rather than a name an ARN is built from — so a record carries the call, its parameters
    // and its outcome instead of a resource list built from part of one.
}

/// The sentence the caller of a refused call was answered with, out of the text the shared
/// reader took off the refusal's `Display`.
///
/// `<code> [<class>]: <sentence>` is how this service's own refusal type renders itself, and
/// the leading two are what the record already carries (`errorCode`) or what the refusal body
/// states under its own members, so only the sentence is left. Any other rendering — a
/// modelled error of this model, whose `Display` is `<shape>: <sentence>` and whose shape
/// name the shared reader has already stripped — is handed back as it came.
fn answered_sentence<'a>(code: &str, rendered: &'a str) -> &'a str {
    rendered
        .strip_prefix(code)
        .and_then(|rest| rest.strip_prefix(" ["))
        .and_then(|rest| rest.split_once("]: "))
        .map_or(rendered, |(_class, sentence)| sentence)
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in when
/// nothing about the request says otherwise: the MODELLED wire form is `restJson1`
/// (`smithy_query(query="service_info")` reports the one protocol `restJson1`), which carries
/// its bodies as `application/json` and resolves an error shape from `x-amzn-errortype`.
///
/// It is not the envelope a row of the table below actually renders such a failure in: this
/// service answers in TWO wire forms ([`crate::service::rpc_wire_form`]), so each row drives
/// the framework's sequence with the envelope of the form the REQUEST names
/// ([`InTheFormAddressed`]) and a call in the RPC form is refused in that form's envelope.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    errortype_header: true,
};

/// One audited operation, served in the WIRE FORM the request addressed it in.
///
/// A row of an audited table drives the framework's own deserialize -> validate -> handle ->
/// serialize sequence itself, and that sequence takes the envelope its framework-level
/// failures render in as a value. One fixed envelope is right for a service with one wire
/// form; this service answers in two ([`crate::service::rpc_wire_form`]), so a row that
/// rendered every pre-dispatch refusal in the modelled form's envelope would answer a call
/// made in the RPC form under the other form's media type. This wrapper takes the envelope
/// off the definition the request is being served through — the same reading the generated
/// per-operation shim makes — so recording a call cannot change the form its answer is
/// stated in.
///
/// Nothing else about the call changes: the audited operation INSIDE is what the sequence
/// calls, so the record is still built from that operation's own input and outcome, and
/// nothing is awaited after the sequence returns (the record the handler held is taken by the
/// layer outside this one).
pub struct InTheFormAddressed<O> {
    operation: O,
}

impl<O> InTheFormAddressed<O> {
    /// Serve `operation` in the form each request addresses it in.
    pub const fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for InTheFormAddressed<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r ::aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, ::aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let envelope = svc.definition().wire_protocol(req).envelope();
            smithy_server_runtime::run_operation_http(&self.operation, svc, req, ctx, envelope)
                .await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: wrapping must not change which
        // credentials sign a call.
        self.operation.auth_schemes()
    }
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for
/// an operation that only REPORTS state, `mutates` for one that CHANGES what the account then
/// holds — which is the event's `readOnly`, and what a lookup can filter on.
///
/// Each row is served through [`InTheFormAddressed`], so the answer is stated in the wire form
/// the request addressed it in; the audited call stays INSIDE it, which is what keeps the
/// record built from the operation's own input and output.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| InTheFormAddressed::new(audited),
            );
        )*
    }};
}

/// A call that only REPORTS state, as the rows of [`audited!`] name that kind.
const fn reports() -> ::service_common::audited_operation::CallKind {
    ::service_common::audited_operation::CallKind::Reporting
}

/// A call that CHANGES what the account then holds, as the rows of [`audited!`] name that
/// kind.
const fn mutates() -> ::service_common::audited_operation::CallKind {
    ::service_common::audited_operation::CallKind::Mutating
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the 76 operations `smithy_query(query="digest")` lists — so an
/// operation is auditable because this service serves it and not because someone remembered
/// to add it; one this emulator has not implemented answers 501 and the wrapper records
/// nothing for it, so it becomes auditable the moment it serves a call.
///
/// The kind per row is the operation's own semantics, which this model also states on the
/// wire (`smithy_query(query="digest")` gives each operation's HTTP binding): `reports` for
/// every operation bound to `GET`, and for the three `BatchGet*` reads and
/// `ListNotebookMetadata`, which are bound to `POST` only because the identifiers or filters
/// they read by travel in the body; `mutates` for every operation that creates, imports,
/// starts, stops, cancels, terminates, tags, updates or deletes something the account then
/// holds, `CreatePresignedNotebookUrl` among them — it hands out an authentication token.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(AthenaAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        batch_get_named_query::BatchGetNamedQuery => reports,
        batch_get_prepared_statement::BatchGetPreparedStatement => reports,
        batch_get_query_execution::BatchGetQueryExecution => reports,
        cancel_capacity_reservation::CancelCapacityReservation => mutates,
        create_capacity_reservation::CreateCapacityReservation => mutates,
        create_data_catalog::CreateDataCatalog => mutates,
        create_named_query::CreateNamedQuery => mutates,
        create_notebook::CreateNotebook => mutates,
        create_prepared_statement::CreatePreparedStatement => mutates,
        create_presigned_notebook_url::CreatePresignedNotebookUrl => mutates,
        create_system_table_configuration::CreateSystemTableConfiguration => mutates,
        create_work_group::CreateWorkGroup => mutates,
        delete_capacity_reservation::DeleteCapacityReservation => mutates,
        delete_data_catalog::DeleteDataCatalog => mutates,
        delete_named_query::DeleteNamedQuery => mutates,
        delete_notebook::DeleteNotebook => mutates,
        delete_prepared_statement::DeletePreparedStatement => mutates,
        delete_system_table_configuration::DeleteSystemTableConfiguration => mutates,
        delete_work_group::DeleteWorkGroup => mutates,
        export_notebook::ExportNotebook => reports,
        get_calculation_execution::GetCalculationExecution => reports,
        get_calculation_execution_code::GetCalculationExecutionCode => reports,
        get_calculation_execution_status::GetCalculationExecutionStatus => reports,
        get_capacity_assignment_configuration::GetCapacityAssignmentConfiguration => reports,
        get_capacity_reservation::GetCapacityReservation => reports,
        get_data_catalog::GetDataCatalog => reports,
        get_database::GetDatabase => reports,
        get_named_query::GetNamedQuery => reports,
        get_notebook_metadata::GetNotebookMetadata => reports,
        get_prepared_statement::GetPreparedStatement => reports,
        get_query_execution::GetQueryExecution => reports,
        get_query_result_stream::GetQueryResultStream => reports,
        get_query_results::GetQueryResults => reports,
        get_query_runtime_statistics::GetQueryRuntimeStatistics => reports,
        get_resource_dashboard::GetResourceDashboard => reports,
        get_session::GetSession => reports,
        get_session_endpoint::GetSessionEndpoint => reports,
        get_session_status::GetSessionStatus => reports,
        get_system_table_configuration::GetSystemTableConfiguration => reports,
        get_table_metadata::GetTableMetadata => reports,
        get_work_group::GetWorkGroup => reports,
        import_notebook::ImportNotebook => mutates,
        list_application_dpu_sizes::ListApplicationDPUSizes => reports,
        list_calculation_executions::ListCalculationExecutions => reports,
        list_capacity_reservations::ListCapacityReservations => reports,
        list_data_catalogs::ListDataCatalogs => reports,
        list_databases::ListDatabases => reports,
        list_engine_versions::ListEngineVersions => reports,
        list_executors::ListExecutors => reports,
        list_named_queries::ListNamedQueries => reports,
        list_notebook_metadata::ListNotebookMetadata => reports,
        list_notebook_sessions::ListNotebookSessions => reports,
        list_prepared_statements::ListPreparedStatements => reports,
        list_query_executions::ListQueryExecutions => reports,
        list_sessions::ListSessions => reports,
        list_system_table_statuses::ListSystemTableStatuses => reports,
        list_table_metadata::ListTableMetadata => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_work_groups::ListWorkGroups => reports,
        put_capacity_assignment_configuration::PutCapacityAssignmentConfiguration => mutates,
        start_calculation_execution::StartCalculationExecution => mutates,
        start_query_execution::StartQueryExecution => mutates,
        start_session::StartSession => mutates,
        stop_calculation_execution::StopCalculationExecution => mutates,
        stop_query_execution::StopQueryExecution => mutates,
        tag_resource::TagResource => mutates,
        terminate_session::TerminateSession => mutates,
        untag_resource::UntagResource => mutates,
        update_capacity_reservation::UpdateCapacityReservation => mutates,
        update_data_catalog::UpdateDataCatalog => mutates,
        update_named_query::UpdateNamedQuery => mutates,
        update_notebook::UpdateNotebook => mutates,
        update_notebook_metadata::UpdateNotebookMetadata => mutates,
        update_prepared_statement::UpdatePreparedStatement => mutates,
        update_system_table_configuration::UpdateSystemTableConfiguration => mutates,
        update_work_group::UpdateWorkGroup => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::answered_sentence;

    /// The sentence a record carries is the one the CALLER read, whichever way the refusal
    /// this service answered renders itself.
    #[test]
    fn a_record_states_the_sentence_the_caller_was_answered_with() {
        // (case, the code the record carries, the text the shared reader took off `Display`,
        // the sentence the record must state)
        let rows: [(&str, &str, &str, &str); 5] = [
            (
                "this service's own refusal, which renders its class beside the shape name",
                "InvalidRequestException",
                "InvalidRequestException [INVALID_INPUT]: No output location provided.",
                "No output location provided.",
            ),
            (
                "another class of the same refusal shape",
                "InvalidRequestException",
                "InvalidRequestException [NOT_FOUND]: Idempotent parameters do not match",
                "Idempotent parameters do not match",
            ),
            (
                "a refusal whose shape name the shared reader already stripped",
                "AccessDeniedException",
                "You are not authorized to perform: athena:StartQueryExecution",
                "You are not authorized to perform: athena:StartQueryExecution",
            ),
            (
                "a sentence that itself holds a bracketed clause",
                "InvalidRequestException",
                "InvalidRequestException [INVALID_INPUT]: line 1:8: mismatched input '['",
                "line 1:8: mismatched input '['",
            ),
            (
                "a sentence naming another shape, which is no prefix of this one",
                "InvalidRequestException",
                "ResourceNotFoundException [NOT_FOUND]: nothing of the sort",
                "ResourceNotFoundException [NOT_FOUND]: nothing of the sort",
            ),
        ];

        for (case, code, rendered, expected) in rows {
            let stated = answered_sentence(code, rendered);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the record to state {expected:?}, got {stated:?}"
            );
        }
    }
}
