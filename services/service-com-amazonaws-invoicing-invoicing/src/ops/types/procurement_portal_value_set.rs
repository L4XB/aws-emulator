// SPDX-License-Identifier: CC0-1.0

//! The `ProcurementPortalName` value set, as the rest of this crate reads it: every value
//! the modelled enum admits, and which of those values names a procurement PORTAL.
//!
//! The values themselves are the model snapshot's
//! ([`PROCUREMENT_PORTAL_NAME_VALUES`], rendered from
//! `smithy-model/com-amazonaws-invoicing-invoicing.json` beside the other generated types),
//! so what the shared enum declares is read off the rendered shape. What this module adds
//! is the one distinction the enum's own documentation draws and no constraint trait can
//! express: one of its values names NO portal, so the portal CATALOG and the identifier
//! resolution built on it hold one entry fewer than the enum has values.
//!
//! That distinction is also what the service SERVES: the portals are the values a request
//! naming a portal is held to, which is why the create's boundary request is declared
//! against them (`create_procurement_portal_preference_request.rs`, from the crate's overlay
//! model) rather than against the shared enum — a refusal advertises the set the service
//! serves, and the value that names no portal is served by no surface of this service.
//!
//! WHY it is declared HERE rather than beside the rendered values. Every file under
//! `types/` that carries `@generated` is rewritten from the snapshot by a model update,
//! which would take this distinction back off; this module is hand-written, so an update
//! neither overwrites nor deletes it. Its `mod` line lives in `src/ops/types_local/mod.rs`,
//! which is the module the generated `types/mod.rs` loads the crate's hand-written types
//! from.
#![allow(unused_imports)]

// The values this module partitions are the MODELLED ones, rendered from the snapshot
// beside the other generated types. Reached by their absolute path rather than through
// `super`, because this module is loaded through `src/ops/types_local/mod.rs` — the module
// a model update does not rewrite — rather than as a child of the generated `types/mod.rs`.
use crate::ops::types::*;

/// `ProcurementPortalName$CUSTOM` — the one value of that enum which names no procurement
/// portal: a preference stating it asks for "an Amazon EventBridge event for each matching
/// e-invoice instead of delivering e-invoices to a procurement portal"
/// (`smithy_query(query="doc", shape="CreateProcurementPortalPreferenceRequest",
/// member="ProcurementPortalName")`), and the members that configure a portal CONNECTION
/// are each documented as unsupported for it.
///
/// This service serves no portal for it, so no request of this service admits it: the
/// create's boundary request is declared against [`PROCUREMENT_PORTAL_NAMES`] (see
/// `create_procurement_portal_preference_request.rs`) and refuses it like any other value
/// outside that set.
pub const PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL: &str = "CUSTOM";

/// Every procurement PORTAL this service serves: the values of `ProcurementPortalName`
/// other than [`PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL`], which are also the values a
/// request naming a portal is held to.
///
/// A PORTAL — something `ListProcurementPortals` reports ("the Amazon Web
/// Services-supported procurement portals for e-invoice delivery and purchase order
/// retrieval"), `ListProcurementPortalSuppliers` has allowlisted suppliers for, a
/// `PortalIdentifier` resolves to, and a preference may name — is one of these.
///
/// Stated as a list rather than filtered at run time, so it can be read in a `const`
/// context the way the rendered value set can; the test below pins it against the enum, so
/// the two cannot drift when the snapshot is refreshed.
pub const PROCUREMENT_PORTAL_NAMES: &[&str] = &["COUPA", "JAGGAER", "SAP_BUSINESS_NETWORK", "ZIP"];

#[cfg(test)]
mod tests {
    use super::*;

    /// The portals are the enum's values minus the one that names no portal — whatever
    /// values a refreshed snapshot declares. A snapshot that adds a portal adds it to the
    /// catalog, and one that drops a value drops it from both, so neither list can be
    /// edited on its own.
    #[test]
    fn the_portals_are_the_value_set_without_the_one_that_names_no_portal() {
        let derived: Vec<&str> = PROCUREMENT_PORTAL_NAME_VALUES
            .iter()
            .copied()
            .filter(|value| *value != PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL)
            .collect();
        assert_eq!(
            derived,
            PROCUREMENT_PORTAL_NAMES.to_vec(),
            "case ProcurementPortalName: expected the portals to be the value set \
             {PROCUREMENT_PORTAL_NAME_VALUES:?} without \
             {PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL}, got {PROCUREMENT_PORTAL_NAMES:?}"
        );
    }

    /// The value that names no portal is one the enum actually declares: a snapshot that
    /// stopped declaring it would leave this module subtracting nothing.
    #[test]
    fn the_value_that_names_no_portal_is_one_of_the_value_set() {
        assert!(
            PROCUREMENT_PORTAL_NAME_VALUES.contains(&PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL),
            "case {PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL}: expected the value set \
             {PROCUREMENT_PORTAL_NAME_VALUES:?} to declare it"
        );
    }
}
