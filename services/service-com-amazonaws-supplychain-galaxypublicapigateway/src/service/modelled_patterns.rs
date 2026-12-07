// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s of this model the framework's boundary DECLARES and cannot
//! APPLY, applied before any handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//! admit is refused `ValidationException` (HTTP 400) naming that member, before any state
//! this service holds is looked at — so a malformed value never reaches the store, is never
//! persisted and is never answered as a lookup failure instead. That holds for EVERY
//! expression the model declares, including one no character grammar can state on its own.
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and treats
//! one it cannot compile as satisfied, and that crate has no look-around, so a member whose
//! expression carries one was admitted whatever it held
//! (`::service_common::unapplied_patterns`, the tree's statement of this rule and its home,
//! which this module calls).
//!
//! Neither a member nor an expression is named here: which positions of an operation's input
//! carry such an expression is read off that operation's own input schema, and the CHECK is
//! the model's own expression text. So the requirement reaches a request for whatever member
//! of whatever operation declares one, and a model refresh needs no edit here.
//!
//! What is this service's OWN, and all that lives here: the error code such a refusal
//! travels under, and the words — the one envelope every constraint refusal of this service
//! is carried in ([`super::validation`]), so a clause about one member reads the same
//! whichever walk found it. The clauses about ONE member keep the order the framework's own
//! leaf walk collected them in — a bound before an expression — which is the order this
//! service already states two clauses about one value in
//! ([`super::instance_authorization::resource_name_refusal`]).
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so the expression cannot be applied there: it has to be applied
//! to the REQUEST, against the input schema of the operation the request named. A
//! per-operation wrapper has both, which is why this is one.
//!
//! Every operation of this service is served behind it, because which of them declare such an
//! expression is read off their input schemas rather than listed anywhere. An operation whose
//! input declares none pays almost nothing — the schema is read first, and a request it has
//! nothing to say about is handed straight on — and a request the wrapper does not refuse is
//! served by exactly the operation the generated table names, so every status, shape and
//! message this service answers with is unchanged. The cost of the pass is the deliberate one
//! every per-operation refusal layer pays: a request whose operation declares such an
//! expression is read twice, here and in the operation's own sequence, because the framework
//! hands no already-built input to an operation.

use std::marker::PhantomData;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::front_door::worded_rejection;
use ::service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, unapplied_violations,
};
use ::service_common::validation::refusing_violations;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    Service,
};

/// One modelled operation of this service, served so that every constraint its request
/// breaks is stated — the ones the boundary validator applies and the ones it declares and
/// cannot.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation the
/// generated routing table names for this key, built from the SAME shared engine, and a
/// request this wrapper has nothing to say about is handed to it untouched.
struct ApplyingEveryModelledPattern<Op> {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// The operation this wrapper stands in front of, carried as a TYPE alone: the check
    /// needs its input shape to read the request into and its input schema to read the
    /// declared expressions off, and nothing else.
    operation: PhantomData<fn() -> Op>,
}

impl<Op> ApplyingEveryModelledPattern<Op> {
    /// Serve `served` behind this check.
    fn new(served: Box<dyn ErasedOperation>) -> Self {
        Self {
            served,
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ApplyingEveryModelledPattern<Op> {
    /// How this service refuses `req` when it breaks an expression the boundary validator
    /// will not apply, or `None` when it breaks none — which leaves the request to the
    /// operation behind this one, whose refusals are unchanged.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: a layer that read the request with a different codec from the
        // operation behind it would find a different violation set, or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        // Read first, and for most requests the whole of this layer's work: an operation
        // whose input declares no such expression, and a request whose values satisfy the
        // ones it does, is handed straight on.
        let unapplied = unapplied_violations::<Op>(protocol, req);
        if unapplied.is_empty() {
            return None;
        }
        // The constraints the boundary DOES apply, from the same shared collecting walk the
        // framework's own refusal travels through, so a request breaking both classes is one
        // counted refusal stating a clause for each.
        let walked = refusing_violations::<Op>(protocol, req);
        let violations = stated_together_keeping_clause_order(Op::INPUT_SCHEMA, walked, unapplied);
        // `envelope` answers `None` only for an empty violation set, which the guard above
        // has already left to the operation.
        let message = super::validation::envelope(&violations)?;
        Some(worded_rejection(
            svc,
            req,
            violations,
            Refused {
                code: super::validation::VALIDATION_EXCEPTION.to_string(),
                message,
            },
        ))
    }
}

impl<Op: Operation> ErasedOperation for ApplyingEveryModelledPattern<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// File one operation under its own modelled name, behind the check.
fn serve<Op: Operation + ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: Op,
) {
    table.add_operation(
        Op::NAME,
        Box::new(ApplyingEveryModelledPattern::<Op>::new(Box::new(
            operation,
        ))),
    );
}

/// Serve each `crate::ops::<module>::<Operation>` behind the check, built from the shared
/// engine — one line per modelled operation.
macro_rules! serve_each {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            serve(
                $table,
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )+
    };
}

/// The same modelled operations the generated table holds, each served behind the check,
/// and each built from the SAME shared engine so a wrapped operation reads and writes the
/// one store.
///
/// EVERY operation of this model is listed, because which of them declare an expression the
/// boundary cannot apply is read off their own input schemas rather than from this list.
pub(super) fn applying_every_modelled_pattern<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_each!(
        &mut table,
        engine,
        create_bill_of_materials_import_job::CreateBillOfMaterialsImportJob,
        create_data_integration_flow::CreateDataIntegrationFlow,
        create_data_lake_dataset::CreateDataLakeDataset,
        create_data_lake_namespace::CreateDataLakeNamespace,
        create_instance::CreateInstance,
        delete_data_integration_flow::DeleteDataIntegrationFlow,
        delete_data_lake_dataset::DeleteDataLakeDataset,
        delete_data_lake_namespace::DeleteDataLakeNamespace,
        delete_instance::DeleteInstance,
        get_bill_of_materials_import_job::GetBillOfMaterialsImportJob,
        get_data_integration_event::GetDataIntegrationEvent,
        get_data_integration_flow::GetDataIntegrationFlow,
        get_data_integration_flow_execution::GetDataIntegrationFlowExecution,
        get_data_lake_dataset::GetDataLakeDataset,
        get_data_lake_namespace::GetDataLakeNamespace,
        get_instance::GetInstance,
        list_data_integration_events::ListDataIntegrationEvents,
        list_data_integration_flow_executions::ListDataIntegrationFlowExecutions,
        list_data_integration_flows::ListDataIntegrationFlows,
        list_data_lake_datasets::ListDataLakeDatasets,
        list_data_lake_namespaces::ListDataLakeNamespaces,
        list_instances::ListInstances,
        list_tags_for_resource::ListTagsForResource,
        send_data_integration_event::SendDataIntegrationEvent,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_data_integration_flow::UpdateDataIntegrationFlow,
        update_data_lake_dataset::UpdateDataLakeDataset,
        update_data_lake_namespace::UpdateDataLakeNamespace,
        update_instance::UpdateInstance,
    );
    table
}
