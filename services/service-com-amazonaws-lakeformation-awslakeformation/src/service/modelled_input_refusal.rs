// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request the framework refused before any handler ran.
//!
//! # The rule
//!
//! A request this service refuses for its input alone is answered the way the LAYER that
//! judges that input answers it:
//!
//! * a refusal this service WORDS ITSELF — a member supplied with no content
//!   ([`super::blank_member_refusal`]), a value outside a modelled enum's value set
//!   ([`super::enum_value_refusal`]) and a value that is not an Amazon Web Services account id
//!   ([`super::account_id_refusal`]) — is the modelled `InvalidInputException`, whose own
//!   member `Message` carries the sentence, under `x-amzn-errortype: InvalidInputException`;
//! * every OTHER refusal keeps the model's own constraint report —
//!   `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint:
//!   <requirement>` — in the framework's own body, whose prose member is `message`, under
//!   `ValidationException`. That report QUOTES the value it refused, which is the only place
//!   the server reports the offending input back, so the value in it is the whole value the
//!   request carried.
//!
//! # Why a per-operation layer
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the VIOLATIONS alone — never
//! the request they were found in, nor which operation they refuse — and it chooses a code and
//! a sentence that the framework then writes into its OWN body. Neither half of the rule above
//! can be stated from there:
//!
//! * the modelled shape has to be SERIALIZED through the model's own schema to carry its own
//!   `Message` member, which is the path a handler-raised `InvalidInputException` takes — so
//!   one rule answers the same way whichever layer catches it (the boundary for a member sent
//!   empty, the handler for one sent as whitespace, which every modelled constraint admits);
//! * the framework's validating walk stores a SHORTENED rendering of a long value (a prefix
//!   plus `... [<n> bytes]`, `vendor/smithy-schema-server/src/constraints.rs`, read-only from
//!   here), which is wire text AWS never sends, and the request is the only place the whole
//!   value can be read back from.
//!
//! Nothing here re-implements a check or finds its own violations: they come from the tree's
//! shared collecting walk
//! ([`::service_common::validation::refusing_violations_withholding_sensitive`], which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns every
//! bound on what one clause may quote, including the value of a member the model marks
//! `@sensitive`, which stays withheld). What is CHOSEN here is the shape and the sentence, and
//! both are chosen in one place ([`stated_refusal`]) that the seam above reads too.
//!
//! Every modelled operation is served behind this layer, because the three classes it words
//! are not an operation's to have: a member bounded below by one character, an enumerated
//! member and a member naming an account are declared across this model's shapes, and a
//! request of any operation that carries one is refused the same way. A request the layer does
//! not refuse — every request that breaks no modelled rule — is handed to the operation
//! untouched.

use ::std::collections::HashMap;
use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::validation::refusing_violations_withholding_sensitive;
use ::smithy_server_runtime::{
    protocol_error_response_with, BoxFuture, ErasedOperation, Operation, OperationContext,
    PreDispatchProtocol, Refusal, Refused, ServerHttpProtocol, Service, Violation,
};

use crate::ops::types::InvalidInputException;

/// The modelled error this service answers invalid input with, as `x-amzn-errortype` names the
/// shape.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// `InvalidInputException`'s modelled `@httpError`
/// (`smithy_query(query="shape",shape="InvalidInputException")`).
const INVALID_INPUT_STATUS: u16 = 400;

/// The code the framework names a refusal it worded itself by, for the telemetry row below.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The envelope a refusal of one of this service's operations renders in: this service speaks
/// `restJson1` (`smithy_query(query="service_info")`), which is the same value the generated
/// per-operation walk passes the framework's own renderer.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// How this service WORDS a refusal of a request's input: the three classes it states itself,
/// in the order it states them.
///
/// The one place those words are chosen, read by both paths — this layer, which carries them in
/// the modelled shape, and [`crate::service::EmulatedService::override_refusal`], which is what
/// answers a refusal raised outside a modelled operation's own walk. `None` leaves the refusal
/// to the framework's own report.
///
/// The order is the order a caller has to fix the request in: a member that states nothing at
/// all, then a value its own type does not carry, then a value that is not an account id.
pub(super) fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    stated_for(violations)
}

/// [`stated_refusal`] over the violations themselves, which is what both callers hold: the
/// seam is handed a [`Refusal`] and this layer the collected violations, and neither has to
/// copy them to ask.
fn stated_for(violations: &[Violation]) -> Option<Refused> {
    super::blank_member_refusal::blank_member(violations)
        .or_else(|| super::enum_value_refusal::outside_enum(violations))
        .or_else(|| super::account_id_refusal::outside_the_account_id_form(violations))
}

/// One wrapper per modelled operation, keyed by the name the model names that operation by
/// ([`Operation::NAME`], the same key the generated routing table uses).
///
/// Built once when the service is constructed, never per request. Each wrapper holds the
/// operation it serves, constructed from the SAME shared engine the generated routing table
/// constructs its own from, so a request this layer does not refuse reaches the same store
/// through the same handler — an operation holds nothing but that engine.
pub(crate) fn stated_refusal_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrappers: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    register_every_operation!(
        wrappers,
        engine,
        add_lf_tags_to_resource::AddLFTagsToResource,
        analyze_access::AnalyzeAccess,
        assume_decorated_role_with_saml::AssumeDecoratedRoleWithSAML,
        attach_rls_policy::AttachRLSPolicy,
        batch_grant_permissions::BatchGrantPermissions,
        batch_revoke_permissions::BatchRevokePermissions,
        cancel_transaction::CancelTransaction,
        commit_transaction::CommitTransaction,
        create_data_cells_filter::CreateDataCellsFilter,
        create_lake_formation_identity_center_configuration::CreateLakeFormationIdentityCenterConfiguration,
        create_lake_formation_opt_in::CreateLakeFormationOptIn,
        create_lf_tag::CreateLFTag,
        create_lf_tag_expression::CreateLFTagExpression,
        create_rls_policy::CreateRLSPolicy,
        delete_data_cells_filter::DeleteDataCellsFilter,
        delete_lake_formation_identity_center_configuration::DeleteLakeFormationIdentityCenterConfiguration,
        delete_lake_formation_opt_in::DeleteLakeFormationOptIn,
        delete_lf_tag::DeleteLFTag,
        delete_lf_tag_expression::DeleteLFTagExpression,
        delete_objects_on_cancel::DeleteObjectsOnCancel,
        delete_rls_policy::DeleteRLSPolicy,
        deregister_resource::DeregisterResource,
        describe_lake_formation_identity_center_configuration::DescribeLakeFormationIdentityCenterConfiguration,
        describe_resource::DescribeResource,
        describe_transaction::DescribeTransaction,
        detach_rls_policy::DetachRLSPolicy,
        extend_transaction::ExtendTransaction,
        get_data_cells_filter::GetDataCellsFilter,
        get_data_lake_principal::GetDataLakePrincipal,
        get_data_lake_settings::GetDataLakeSettings,
        get_effective_permissions_for_path::GetEffectivePermissionsForPath,
        get_glue_function_session_context::GetGlueFunctionSessionContext,
        get_lf_tag::GetLFTag,
        get_lf_tag_expression::GetLFTagExpression,
        get_query_state::GetQueryState,
        get_query_statistics::GetQueryStatistics,
        get_resource_lf_tags::GetResourceLFTags,
        get_rls_policy::GetRLSPolicy,
        get_table_objects::GetTableObjects,
        get_temporary_data_location_credentials::GetTemporaryDataLocationCredentials,
        get_temporary_glue_function_credentials::GetTemporaryGlueFunctionCredentials,
        get_temporary_glue_partition_credentials::GetTemporaryGluePartitionCredentials,
        get_temporary_glue_table_credentials::GetTemporaryGlueTableCredentials,
        get_work_unit_results::GetWorkUnitResults,
        get_work_units::GetWorkUnits,
        grant_permissions::GrantPermissions,
        list_data_cells_filter::ListDataCellsFilter,
        list_lake_formation_opt_ins::ListLakeFormationOptIns,
        list_lf_tag_expressions::ListLFTagExpressions,
        list_lf_tags::ListLFTags,
        list_permissions::ListPermissions,
        list_resources::ListResources,
        list_rls_policies::ListRLSPolicies,
        list_rls_policy_attachments::ListRLSPolicyAttachments,
        list_table_storage_optimizers::ListTableStorageOptimizers,
        list_transactions::ListTransactions,
        put_data_lake_settings::PutDataLakeSettings,
        register_resource::RegisterResource,
        remove_lf_tags_from_resource::RemoveLFTagsFromResource,
        revoke_permissions::RevokePermissions,
        search_databases_by_lf_tags::SearchDatabasesByLFTags,
        search_tables_by_lf_tags::SearchTablesByLFTags,
        start_query_planning::StartQueryPlanning,
        start_transaction::StartTransaction,
        update_data_cells_filter::UpdateDataCellsFilter,
        update_lake_formation_identity_center_configuration::UpdateLakeFormationIdentityCenterConfiguration,
        update_lf_tag::UpdateLFTag,
        update_lf_tag_expression::UpdateLFTagExpression,
        update_resource::UpdateResource,
        update_rls_policy::UpdateRLSPolicy,
        update_table_objects::UpdateTableObjects,
        update_table_storage_optimizer::UpdateTableStorageOptimizer,
    );
    wrappers
}

/// File one wrapper per operation named, each constructed from the shared engine.
///
/// A macro rather than a written-out list of calls: the only thing that varies per operation
/// is its module and its type, and the model's own operation NAME is read off the operation
/// itself ([`register`]), so the table cannot be keyed by a hand-typed name that drifts from
/// the model.
macro_rules! register_every_operation {
    ($wrappers:ident, $engine:ident, $( $module:ident :: $operation:ident ),* $(,)?) => {
        $(
            register(
                &mut $wrappers,
                crate::ops::$module::$operation::new(Arc::clone($engine)),
            );
        )*
    };
}
use register_every_operation;

/// File one operation's wrapper under the key the model names that operation by, read off the
/// operation itself.
fn register<Op: Operation + ErasedOperation>(
    wrappers: &mut HashMap<&'static str, Box<dyn ErasedOperation>>,
    operation: Op,
) {
    wrappers.insert(Op::NAME, Box::new(StatedRefusal { operation }));
}

/// One modelled operation, served so that a request refused before its handler ran is answered
/// in the shape this service carries that refusal in and quotes the value the request carried.
///
/// It makes no routing decision and holds no state of its own beyond the operation it wraps,
/// which reaches the one shared engine. A request this wrapper does not refuse is handed to
/// that operation untouched, so the framework still owns the whole deserialize -> validate ->
/// handle -> serialize sequence and every status, shape and message it answers with.
///
/// The cost is DELIBERATE: the request's body is read twice, here and in the operation's own
/// sequence, because the framework hands no already-built input to an operation. It is bounded
/// by the body limits the framework already enforces.
struct StatedRefusal<Op> {
    operation: Op,
}

impl<Op: Operation + ErasedOperation> ErasedOperation for StatedRefusal<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = ::std::time::Instant::now();
            // The whole refusal is decided — and every borrow of the service it is decided
            // through taken and dropped — BEFORE the await below.
            if let Some((response, code)) = stated::<Op>(svc, req) {
                // The row the framework's own sequence would have recorded for this request,
                // so a refused one is not a hole in the telemetry series.
                record_refusal::<Op>(ctx, started.elapsed(), response.status().as_u16(), code);
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The answer `req` earns from `Op`'s own modelled constraints, and the code it names — or
/// `None` when the request breaks none of them, which is every request the operation goes on
/// to serve.
///
/// Per OPERATION only in the two things it reads off one — the input type the request is read
/// as and the input schema it is walked against — so everything either answer is built from is
/// [`answered`]'s, one body for every operation.
fn stated<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<(RtResponse, &'static str)> {
    // The codec the request is SERVED in: this service answers through a protocol of its own
    // ([`super::rest_json_error_body`]), and a pass that read the request with a different
    // codec would find a different violation set.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let violations = refusing_violations_withholding_sensitive::<Op>(protocol, req);
    answered(protocol, violations)
}

/// How this service answers the violations of one request: the modelled shape for a refusal it
/// words itself, and the framework's own report — over the values the request carried — for
/// every other.
fn answered(
    protocol: &dyn ServerHttpProtocol,
    violations: Vec<Violation>,
) -> Option<(RtResponse, &'static str)> {
    if violations.is_empty() {
        return None;
    }
    if let Some(stated) = stated_for(&violations) {
        let response = modelled_refusal(protocol, stated.message)?;
        return Some((response, INVALID_INPUT_EXCEPTION));
    }
    Some((
        protocol_error_response_with(
            RESTJSON_ENVELOPE,
            ProtocolError::Invalid(violations),
            None,
        ),
        VALIDATION_EXCEPTION,
    ))
}

/// `message` as this service answers it: the modelled client error, serialized through the
/// model's own schema in the envelope of the protocol the request is served in — the same path
/// a handler-raised `InvalidInputException` takes, and therefore the same body.
fn modelled_refusal(protocol: &dyn ServerHttpProtocol, message: String) -> Option<RtResponse> {
    let refusal = InvalidInputException {
        message: Some(message),
    };
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_INVALID_INPUT_EXCEPTION,
            INVALID_INPUT_EXCEPTION,
            INVALID_INPUT_STATUS,
        )
        .map_err(|error| {
            // A refusal that will not serialize leaves the request to the framework, which
            // refuses it in its own envelope — the very divergence this layer removes, so it
            // is logged rather than passed over silently.
            ::tracing::warn!(
                %error,
                "this service's modelled refusal would not serialize; it falls back to the \
                 framework's own envelope"
            );
        })
        .ok()
}

/// Record the refusal answered above as the operation row the framework's own sequence would
/// have recorded, so a request refused by this layer is not a hole in the telemetry series:
/// the same classification (from the refusal's status and error shape), the same folded handle
/// (this service's signing name and the operation's own name), and the same already-sanitized
/// request metadata. Everything is gated on a client collecting, exactly as the framework
/// gates it.
fn record_refusal<Op: Operation>(
    ctx: &OperationContext<'_>,
    latency: ::std::time::Duration,
    status: u16,
    code: &str,
) {
    if !::emulator_telemetry::recording_active() {
        return;
    }
    let handle = ::emulator_telemetry::OperationHandle::folded(
        ctx.identity().signing_name_static(),
        Op::NAME,
    );
    ::emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(::emulator_telemetry::OperationFailure::classify(
            status, code,
        )),
        ::smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers)
            .into_metadata(),
    );
}
