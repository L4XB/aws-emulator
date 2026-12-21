// SPDX-License-Identifier: CC0-1.0

//! The boundary request of `CreateProcurementPortalPreference`: the shape every such
//! request is read and validated against.
//!
//! WHY IT IS NOT RENDERED FROM THE SNAPSHOT. The shipped model snapshot declares
//! `ProcurementPortalName` with one value more than this service admits on this request,
//! and in another order. The set a request is HELD to and the set its refusal ADVERTISES
//! are one and the same thing — the member's enum constraint, which the boundary walk
//! enforces and [`crate::service`] renders into the constraint-violation message — so a
//! request read against the snapshot's declaration would both accept a value the service
//! does not serve and advertise a set the service does not serve.
//!
//! What the service serves on this request is the four procurement portals
//! ([`PROCUREMENT_PORTAL_NAMES`]), in the order it lists them, and no value besides. So the
//! request shape is declared from the crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`), which
//! restates it against that value set and is otherwise the snapshot's own declaration —
//! same members, same targets, same constraint traits. Nothing about the wire is
//! hand-written here: the member names, the shape id, every constraint and the value set
//! all come from that model file, and `tests/all/portal_value_set_advertised.rs` pins the
//! one difference between the two models against what the service answers.
//!
//! WHERE IT IS DECLARED. In a HAND-WRITTEN module (a file at a generated path without the
//! `@generated` marker, loaded through `src/ops/types_local/mod.rs`), because every file
//! under `types/` that carries `@generated` is rewritten from the snapshot by a model
//! update, which would take this declaration back off. The generated
//! `create_procurement_portal_preference_types.rs` keeps the operation's OUTPUT, which the
//! snapshot declares as the service answers it.
#![allow(unused_imports)]

// The shapes this request's members target — the nested structures, the lists and their
// elements — are the ones rendered from the snapshot beside the other generated types.
// Reached by their absolute path rather than through `super`, because this module is
// loaded through `src/ops/types_local/mod.rs` rather than as a child of the generated
// `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The input of `CreateProcurementPortalPreference`, read against the overlay model's
/// restatement of `CreateProcurementPortalPreferenceRequest` (see the module docs).
#[smithy_macros::smithy(shape = "com.amazonaws.invoicing#CreateProcurementPortalPreferenceRequest")]
#[derive(Debug, Clone, Default)]
pub struct CreateProcurementPortalPreferenceInput {
    pub procurement_portal_name: String,
    pub buyer_domain: String,
    pub buyer_identifier: String,
    pub einvoice_delivery_email: Option<String>,
    pub supplier_domain: String,
    pub supplier_identifier: String,
    pub selector: Option<ProcurementPortalPreferenceSelector>,
    pub procurement_portal_shared_secret: Option<String>,
    pub procurement_portal_instance_endpoint: Option<String>,
    pub test_env_preference: Option<TestEnvPreferenceInput>,
    pub einvoice_delivery_enabled: bool,
    pub einvoice_delivery_preference: Option<EinvoiceDeliveryPreference>,
    pub purchase_order_retrieval_enabled: bool,
    pub marketplace_punch_out_enabled: Option<bool>,
    pub marketplace_punch_out_preference: Option<MarketplacePunchOutPreference>,
    pub contacts: Option<Vec<Contact>>,
    pub resource_tags: Option<Vec<ResourceTag>>,
    pub client_token: Option<String>,
}
