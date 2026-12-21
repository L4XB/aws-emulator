// SPDX-License-Identifier: CC0-1.0

//! WHICH operations this service's organization-scoped Certificate INVENTORY surface is, and
//! how a refusal of one is told apart from a refusal of the operations beside it.
//!
//! ACM words a constraint clause differently per SURFACE, and the inventory surface is one of
//! them: its recorded refusals open a clause with the position alone in a shorter phrase
//! (`Value at '<member path>'`) than the certificate and tag operations use for the very same
//! violation (`Value of the input at '<member path>'`), and state the FORM a value had to have
//! ahead of the bound it went past, while the ACME surface quotes the submitted value
//! ([`super::StatedBy`]). A refusal reaches the wording seam with the violations ALONE and not
//! the operation they came from — and one member name is declared by inputs on more than one
//! side of the surface (`maxResults`, `nextToken`, `sortBy`) — so the layer cannot be chosen
//! there from the violations: it travels with the OPERATION, which is what this module files.
//!
//! It travels through the tree's shared plumbing for exactly that
//! ([`::service_common::restated_refusal`], whose scope is opened around one operation's whole
//! run and whose [`::service_common::restated_refusal::served_operation`] reads it back at the
//! refusal seam) rather than by re-running the validating walk per operation the way the ACME
//! surface's own wrapper does ([`super::stated_refusals`]). Two reasons, and the first is the
//! whole of it: this layer's clause states no part of the submitted value and no input of this
//! surface declares an expression the framework's boundary cannot apply
//! ([`super::declared_patterns`]), so a second walk would find exactly the violations the
//! framework's own walk already hands to `override_refusal` and add nothing. And a walk bound
//! to each operation is a body PER OPERATION — a read of that operation's own input type — in
//! the one integration-test binary that links every service crate of this workspace at once,
//! which is kept inside the size an x86-64 link admits.
//!
//! The surface is the operations ACM declares on the organization's Certificate inventory —
//! its configuration, its insights, and the findings, usages, related resources and search it
//! serves over the certificates it has collected. They are judged together because the
//! inventory is ONE resource of the organization ([`super::inventory_scope`]), served to one
//! management scope, and a client reading a refusal of any of them matches the same clause.

use service_common::audited_operation::AuditedTable;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};

use super::management_events::{call_kind, AcmAudit};
use super::StatedBy;

/// How an inventory operation of this model is named: every operation of that surface carries
/// this word in its shape name, and no other operation of this service does — which is what
/// makes the membership one predicate rather than a second hand list. The test below holds the
/// model to it.
const INVENTORY: &str = "Inventory";

/// The layer that words a refusal of the operation being served: the inventory surface's for a
/// request addressed to one of its operations, and the certificate and tag operations' for
/// every other request that reaches `Service::override_refusal` (the ACME operations word their
/// own refusals before that seam is reached, and a refusal raised before any operation was
/// reached — the authentication refusal — belongs to no operation at all).
pub(super) fn serving_layer() -> StatedBy {
    match ::service_common::restated_refusal::served_operation() {
        Some(operation) if operation.contains(INVENTORY) => StatedBy::Inventory,
        _ => StatedBy::Certificates,
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served AUDITED and
/// so that a request it refuses is worded by the inventory surface's layer, keyed by its
/// operation shape name — the routing key `ServerProtocol::routing_key` resolves and the
/// generated table is keyed by.
macro_rules! inventory_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(stringify!($operation)),
                |audited, _pre_dispatch| {
                    StatedInventory::serving(stringify!($operation), ::std::boxed::Box::new(audited))
                },
            );
        )+
    };
}

/// Add every modelled operation of this service's Certificate inventory surface to `table`,
/// each served behind the layer that words its refusals.
///
/// Built from the SAME shared engine the generated entry threads into its own copy of these
/// operations, so a wrapped operation reads and writes the one store.
pub(super) fn add_inventory_operations<Eng: Send + Sync + 'static>(
    table: &mut AuditedTable<AcmAudit<Eng>>,
    engine: &Arc<Eng>,
) {
    inventory_operations!(
        table,
        engine,
        get_inventory_configuration::GetInventoryConfiguration,
        get_inventory_insights::GetInventoryInsights,
        list_inventory_findings::ListInventoryFindings,
        list_inventory_related_resources::ListInventoryRelatedResources,
        list_inventory_usages::ListInventoryUsages,
        put_inventory_configuration::PutInventoryConfiguration,
        search_inventory::SearchInventory,
    );
}

/// One inventory operation, served with the operation it is in scope for the span of its own
/// run, so the refusal seam can read which surface the request belongs to.
///
/// Nothing else is re-implemented, and nothing here is generic in the operation: the request
/// is handed to the generated [`ErasedOperation::run`], which owns deserialize -> validate ->
/// handle -> serialize, telemetry and every modelled error, and the scope around it is the
/// tree's shared one.
struct StatedInventory {
    operation: Box<dyn ErasedOperation>,
    /// The operation's shape name, which is what the refusal seam reads back.
    name: &'static str,
}

impl StatedInventory {
    /// Serve `operation`, named `name`, with that name in scope while it runs.
    fn serving(name: &'static str, operation: Box<dyn ErasedOperation>) -> Self {
        Self { operation, name }
    }
}

impl ErasedOperation for StatedInventory {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(::service_common::restated_refusal::serving(
            self.name,
            self.operation.run(svc, req, ctx),
        ))
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    //! The two things about the membership above that a wire test cannot see: that every
    //! operation the model declares on the inventory is served behind the layer that words its
    //! refusals, and that the word the membership turns on names that surface and nothing else.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// Every operation shape name the model declares.
    fn modelled_operations(model: &serde_json::Value) -> Vec<String> {
        model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.split('#').nth(1))
            .map(str::to_string)
            .collect()
    }

    /// The model as it ships beside this crate.
    fn model() -> serde_json::Value {
        let text = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        serde_json::from_str(&text).expect("the model that generated this crate is JSON")
    }

    /// A table holding nothing but this surface's operations, built over its own engine: what
    /// the membership rules below are read off.
    fn inventory_table() -> ::smithy_server_runtime::OperationRoutingTable {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let mut table = AuditedTable::new(
            Arc::new(AcmAudit::new(Arc::clone(&engine))),
            crate::service::management_events::JSON_ENVELOPE,
        );
        add_inventory_operations(&mut table, &engine);
        table.finish()
    }

    /// RULE applied to the whole surface: every operation the model declares on the
    /// organization's Certificate inventory is served behind the layer that words that
    /// surface's refusals, under the same key the generated routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an inventory
    /// operation added to the model and not to the list above fails here instead of silently
    /// answering a refusal in another layer's clause.
    #[test]
    fn every_modelled_inventory_operation_is_served_with_the_inventory_layers_wording() {
        let operations: Vec<String> = modelled_operations(&model())
            .into_iter()
            .filter(|operation| operation.contains(INVENTORY))
            .collect();
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare inventory operations, got none"
        );
        let table = inventory_table();
        for operation in operations {
            assert!(
                table.get(&operation).is_some(),
                "case {operation:?}: every inventory operation must be served behind the layer \
                 that words that surface's refusals"
            );
        }
    }

    /// RULE: the word the membership turns on names the INVENTORY surface and nothing else, so
    /// no certificate, tag or ACME operation is worded by that layer.
    ///
    /// Read off the model, so an operation added later whose name carries the word without
    /// belonging to the surface fails here rather than taking the wrong clause.
    #[test]
    fn the_inventory_word_names_that_surface_alone() {
        let table = inventory_table();
        for operation in modelled_operations(&model()) {
            assert_eq!(
                operation.contains(INVENTORY),
                table.get(&operation).is_some(),
                "case {operation:?}: the operations whose name carries {INVENTORY:?} are exactly \
                 the inventory surface's"
            );
        }
    }

    /// RULE: the layer a refusal is worded by is the one belonging to the request being
    /// refused — the inventory surface's only while one of its operations is being served.
    #[test]
    fn the_served_layer_is_the_certificate_surfaces_outside_an_inventory_operation() {
        assert_eq!(
            serving_layer(),
            StatedBy::Certificates,
            "case \"no inventory operation in flight\": expected the certificate surface's \
             layer, got {:?}",
            serving_layer()
        );
    }
}
