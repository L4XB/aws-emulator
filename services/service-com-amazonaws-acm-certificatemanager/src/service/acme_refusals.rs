// SPDX-License-Identifier: CC0-1.0

//! WHICH operations this service's ACME surface is, and what must hold of them.
//!
//! ACM's surface is served by two validation layers, and their refusals are not worded alike.
//! The CERTIFICATE and tag operations state the input POSITION that failed and nothing of the
//! value that arrived there; the ACME operations — the managed-ACME-server surface added
//! beside them, which this crate serves through the same codegen — are refused by the
//! standard server-side layer in front of them, whose clause QUOTES the rejected value in
//! single quotes ([`super::StatedBy`]). A refusal reaches the wording seam with the violations
//! ALONE and not the operation they came from, and one member name is declared by inputs on
//! both sides of the surface, so the layer cannot be chosen there: it travels with the
//! OPERATION, which is what this module files.
//!
//! The mechanism — what is collected from a request and how the clauses are stated — belongs
//! to [`super::stated_refusals`] and is not restated here. What is here is the MEMBERSHIP of
//! that surface and the two facts about it that only the model can settle: that the list
//! below is the whole of it, and that no input of it carries a `@sensitive` value, which is
//! what makes a clause worded from the submitted value safe.
//!
//! WHAT A QUOTING CLAUSE STATES IS WHAT THE CALLER SENT, AND NOTHING THE WALK WITHHELD. The
//! shared collecting half puts a withheld value back as the framework's own walk would have
//! stored it, so what keeps material out of a clause is the clause's own reading of a position
//! with no submitted TEXT to state — a blob, which has no text rendering at all, keeps the
//! valueless subject ([`super::clause_values`]) — plus the fact that this model declares no
//! `@sensitive` member on any ACME operation's INPUT: its one sensitive shape is an ACME
//! account's contact list, which an ACME account is REPORTED with and no request carries. The
//! second test below holds the model to that, so a sensitive input member added later fails
//! here rather than reaching a clause. Each quoted value is also bounded by the collecting
//! half's own per-value and per-message ceilings, so no response is sized by the request.

use service_common::audited_operation::AuditedTable;
use std::sync::Arc;

use super::management_events::{call_kind, AcmAudit};
use super::StatedBy;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind the
/// per-operation refusal layer ([`super::stated_refusals::wrapping`]) under the ACME
/// surface's wording and keyed by its operation shape name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by.
///
/// The refusal layer wraps the AUDITED operation, so a request this surface SERVES is
/// recorded in the account's event history exactly as every other call of this service is,
/// while a request it refuses before any handler ran reaches no operation and is recorded by
/// nobody ([`super::management_events`]).
macro_rules! acme_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(stringify!($operation)),
                |audited, _pre_dispatch| {
                    super::stated_refusals::wrapping(audited, StatedBy::Acme)
                },
            );
        )+
    };
}

/// Add every modelled operation of this service's ACME surface to `table`, each served behind
/// the layer that words its refusals.
///
/// Built from the SAME shared engine the generated entry threads into its own copy of these
/// operations, so a wrapped operation reads and writes the one store.
///
/// The ACME surface is the operations ACM declares on the ACME resources themselves — the
/// endpoint, its external account bindings, its domain validations and the accounts registered
/// with it. The TAG operations are deliberately absent, ACME resource or not: `TagResource`,
/// `UntagResource` and `ListTagsForResource` are certificate-surface operations that happen to
/// address an ACME resource's ARN, and their recorded refusals state the position alone.
pub(super) fn add_acme_operations<Eng: Send + Sync + 'static>(
    table: &mut AuditedTable<AcmAudit<Eng>>,
    engine: &Arc<Eng>,
) {
    acme_operations!(
        table,
        engine,
        create_acme_domain_validation::CreateAcmeDomainValidation,
        create_acme_endpoint::CreateAcmeEndpoint,
        create_acme_external_account_binding::CreateAcmeExternalAccountBinding,
        delete_acme_domain_validation::DeleteAcmeDomainValidation,
        delete_acme_endpoint::DeleteAcmeEndpoint,
        delete_acme_external_account_binding::DeleteAcmeExternalAccountBinding,
        describe_acme_account::DescribeAcmeAccount,
        describe_acme_domain_validation::DescribeAcmeDomainValidation,
        describe_acme_endpoint::DescribeAcmeEndpoint,
        describe_acme_external_account_binding::DescribeAcmeExternalAccountBinding,
        get_acme_external_account_binding_credentials::GetAcmeExternalAccountBindingCredentials,
        list_acme_accounts::ListAcmeAccounts,
        list_acme_domain_validations::ListAcmeDomainValidations,
        list_acme_endpoints::ListAcmeEndpoints,
        list_acme_external_account_bindings::ListAcmeExternalAccountBindings,
        revoke_acme_account::RevokeAcmeAccount,
        revoke_acme_external_account_binding::RevokeAcmeExternalAccountBinding,
        update_acme_domain_validation::UpdateAcmeDomainValidation,
        update_acme_endpoint::UpdateAcmeEndpoint,
    );
}

#[cfg(test)]
mod tests {
    //! The two things about the membership above that a wire test cannot see: that the
    //! hand-maintained list is the WHOLE ACME surface of the model, and that no input of that
    //! surface carries a value the quoting clause must not state.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// How an ACME operation of this model is named: every operation of that surface carries
    /// this word in its shape name, and no certificate or tag operation does.
    pub(super) const ACME: &str = "Acme";

    /// RULE applied to the whole surface: every operation the model declares on the ACME
    /// resources is served behind the layer that words that surface's refusals, under the
    /// same key the generated routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an ACME operation
    /// added to the model and not to the list above fails here instead of silently answering a
    /// refusal in the other layer's clause.
    #[test]
    fn every_modelled_acme_operation_is_served_with_the_acme_layers_refusal_wording() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.split('#').nth(1))
            .filter(|operation| operation.contains(ACME))
            .collect();
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare ACME operations, got none of {}",
            shapes.len()
        );
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let mut table = AuditedTable::new(
            Arc::new(AcmAudit::new(Arc::clone(&engine))),
            crate::service::management_events::JSON_ENVELOPE,
        );
        add_acme_operations(&mut table, &engine);
        let table = table.finish();
        for operation in operations {
            assert!(
                table.get(operation).is_some(),
                "case {operation:?}: every ACME operation must be served behind the layer that \
                 words that surface's refusals"
            );
        }
    }

    /// How a trait is spelled in the model as it ships: the Smithy AST's absolute trait id.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

    /// Whether `node` — a shape or one of its members — carries the `@sensitive` trait.
    fn is_sensitive(node: &serde_json::Value) -> bool {
        node["traits"]
            .as_object()
            .is_some_and(|traits| traits.contains_key(SENSITIVE_TRAIT))
    }

    /// Every shape and member position reachable from the shape `shape` names, each visited
    /// once: the transitive closure a request can carry a value at, paired with where it was
    /// found so a failure names it.
    fn reachable<'m>(
        shapes: &'m serde_json::Map<String, serde_json::Value>,
        shape: &str,
        seen: &mut Vec<(String, &'m serde_json::Value)>,
    ) {
        let Some(declared) = shapes.get(shape) else {
            return;
        };
        if seen.iter().any(|(id, _)| id == shape) {
            return;
        }
        seen.push((shape.to_string(), declared));
        // A structure's or union's members, and a collection's member, key and value: the
        // positions a request carries values at, each with traits of its own.
        let mut positions: Vec<(String, &serde_json::Value)> = Vec::new();
        if let Some(members) = declared["members"].as_object() {
            positions.extend(
                members
                    .iter()
                    .map(|(name, member)| (format!("{shape}${name}"), member)),
            );
        }
        for step in ["member", "key", "value"] {
            if declared[step].is_object() {
                positions.push((format!("{shape}${step}"), &declared[step]));
            }
        }
        for (at, member) in positions {
            if is_sensitive(member) {
                seen.push((at, member));
            }
            if let Some(target) = member["target"].as_str() {
                reachable(shapes, target, seen);
            }
        }
    }

    /// RULE: no position an ACME operation's INPUT carries a value at is `@sensitive`, which is
    /// what makes the quoting clause of that surface safe to word from the submitted value: the
    /// collecting half restores a value the validating walk withheld, so a sensitive input
    /// member would reach a clause.
    ///
    /// Read off the MODEL over the whole transitive closure of every one of those inputs, so
    /// this is a statement about the service rather than about the members a trace happened to
    /// exercise. A sensitive input member added later fails here, where the remedy is to read
    /// the withholding off the model (as `service_common::sensitive_members` does for another
    /// service) rather than from the violation's own flag.
    #[test]
    fn no_acme_operation_takes_a_sensitive_value_in_its_input() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut walked = 0usize;
        for (id, shape) in shapes {
            let acme = id.split('#').nth(1).is_some_and(|name| name.contains(ACME));
            if shape["type"] != "operation" || !acme {
                continue;
            }
            let Some(input) = shape["input"]["target"].as_str() else {
                continue;
            };
            walked += 1;
            let mut seen: Vec<(String, &serde_json::Value)> = Vec::new();
            reachable(shapes, input, &mut seen);
            let marked: Vec<&str> = seen
                .iter()
                .filter(|(_, node)| is_sensitive(node))
                .map(|(at, _)| at.as_str())
                .collect();
            assert!(
                marked.is_empty(),
                "case {id:?}: an ACME input must carry no @sensitive position, got {marked:?}"
            );
        }
        assert!(
            walked > 1,
            "case setup: the model must declare ACME operations with an input, got {walked}"
        );
    }
}
