Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 417f8c9942a01e1b4287ff295aa0e6946a4cc85d

# The not-found census claims it drives "every implemented operation that can answer not-found" but omits nine of them, including DeleteInboundExternalLink while its sibling delete is covered

_Filed: 2026-12-08T07:48:38Z_
_Operation: DeleteInboundExternalLink | Class: error-response_

> _Note: this issue was identified against the code base at commit `417f8c9942a01e1b4287ff295aa0e6946a4cc85d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/not_found_message_wording.rs` is this crate's census of the ONE not-found answer the whole service gives: it states that its table spans "every implemented operation of this service that can answer not-found" and that "Only the four operations that are still scaffolded (they answer 501) are absent".

Both halves of that claim are false against the code under it:

1. No operation of this crate is scaffolded any more. The scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` / `Scaffolded::not_implemented` appears nowhere in `src/ops/` (only in `src/scaffolded.rs`, where it is defined), so there are no "four operations that are still scaffolded" to be legitimately absent. The one modeled operation without a handler at all is `GetUpdate` (`src/ops/SKIPPED_STUBS.md:21`), which is already filed separately.

2. Nine IMPLEMENTED operations that answer exactly this refusal — each returning `ResourceNotFoundException { message: crate::state::RESOURCE_NOT_FOUND_MESSAGE }` — are absent from the table:
   * `DeleteInboundExternalLink` (`src/ops/delete_inbound_external_link.rs:171`), while the table DOES carry its mirror `DeleteOutboundExternalLink`, so one half of a two-direction surface is governed and the other half is not;
   * `PutLinkFlows` (`src/ops/put_link_flows.rs:229`, `:290`);
   * `UpdateLinkRoutingRule` (`src/ops/update_link_routing_rule.rs:202`, `:234`);
   * `ListLinkRoutingRules` (`src/ops/list_link_routing_rules.rs:188`);
   * `ListCertificateAssociations` (`src/ops/list_certificate_associations.rs:178`);
   * `ListUpdates` (`src/ops/list_updates.rs:200`);
   * `GetAvailableModule` (`src/ops/get_available_module.rs:173`);
   * `GetAvailableModuleVersion` (`src/ops/get_available_module_version.rs:185`);
   * `ListAvailableModuleVersions` (`src/ops/list_available_module_versions.rs:193`).

The constant these paths share states the rule as universal (`src/state.rs:180`: "EVERY not-found path of this service answers with it"), so the census is the only thing holding those nine paths to it over the wire — and it does not. This is the same shape of gap that the FIXED issue `20261123T175354Z-rtbfabric-getoutboundexternallink-error-response` closed for the external-link surface: the table was widened for four of the five external-link calls and the inbound delete was left out, while the module and listing surfaces were never added at all. The table's own `the_table_names_each_operation_once` guard only catches a DUPLICATE row, never a missing one, so nothing fails today.

## Evidence

The census's claim — tests/all/not_found_message_wording.rs:11-23:
  "//! The table spans what the rule generalises over: every implemented operation of
   //! this service that can answer not-found — the gateway surface (reads, updates and
   //! deletes of either kind), the link surface between two gateways (read, create,
   //! accept, reject, update, module flow, delete and the per-gateway listing), the two
   //! external-link surfaces (the outbound links a requester gateway opens and the
   //! inbound links a responder gateway takes), the routing-rule surface and the
   //! certificate surface — so a refusal is pinned for every KIND of resource the store
   //! holds and for every kind of call that resolves one (read, create, update, delete,
   //! list). ... Only the four
   //! operations that are still scaffolded (they answer 501) are absent."

The table itself — tests/all/not_found_message_wording.rs:133-302 (`fn calls`) carries exactly 25 rows: GetRequesterGateway, DeleteRequesterGateway, GetResponderGateway, DeleteResponderGateway, GetLink, DeleteLink, RejectLink, AcceptLink, CreateLink, GetLinkRoutingRule, CreateLinkRoutingRule, AssociateCertificate, GetCertificateAssociation, DisassociateCertificate, DeleteLinkRoutingRule, ListLinks, UpdateLink, UpdateLinkModuleFlow, UpdateRequesterGateway, UpdateResponderGateway, CreateOutboundExternalLink, GetOutboundExternalLink, DeleteOutboundExternalLink, CreateInboundExternalLink, GetInboundExternalLink.
The outbound delete is there — tests/all/not_found_message_wording.rs:281-286:
  "(
            \"DeleteOutboundExternalLink\".to_string(),
            \"DELETE\",
            format!(\"/requester-gateway/{gateway_id}/outbound-external-link/{link_id}\"),
            None,
        ),"
— and no row names `DeleteInboundExternalLink`.

The uncovered path that answers the very refusal under census — src/ops/delete_inbound_external_link.rs:171-181:
  "let Some(released) = store.release_inbound_external_link(&input.gateway_id, &input.link_id)
        else {
            return Err(
                DeleteInboundExternalLinkErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: crate::state::RESOURCE_NOT_FOUND_MESSAGE.to_string(),
                    },
                )
                .into(),
            );
        };"

The other eight omitted paths, each the same construction: src/ops/put_link_flows.rs:290-299 (`Err(crate::state::FlowsRefused::NotFound) => ... RESOURCE_NOT_FOUND_MESSAGE`), src/ops/update_link_routing_rule.rs:234-239, src/ops/list_link_routing_rules.rs:188-193, src/ops/list_certificate_associations.rs:178-185, src/ops/list_updates.rs:200-205, src/ops/get_available_module.rs:173-182, src/ops/get_available_module_version.rs:185-195, src/ops/list_available_module_versions.rs:193-200.

The rule the census exists to hold them to — src/state.rs:180-190:
  "/// EVERY not-found path of this service answers with it, for every kind of
   /// resource this store holds ... and whichever call
   /// addressed it: a read, a create resolving the gateway it is addressed to, an
   /// update or a delete. ... The rule is the wording, not the list
   pub const RESOURCE_NOT_FOUND_MESSAGE: &str = \"The requested resource was not found.\";"

The "four scaffolded operations" the doc exempts no longer exist: grepping `src/` for `SCAFFOLDED, NOT IMPLEMENTED` / `not_implemented` matches only src/scaffolded.rs:7, :263, :272 (the definition), so every one of the 42 handler files under src/ops/ is implemented; the single modeled operation with no handler is named in src/ops/SKIPPED_STUBS.md:21 ("// SKIPPED: GetUpdate — shape missing from model: smithy.api#Unit").

The guard that cannot catch this — tests/all/not_found_message_wording.rs:305-316 (`the_table_names_each_operation_once`) only asserts the names in the table are distinct, never that the table covers a set.

## Steps to Reproduce

1. Read tests/all/not_found_message_wording.rs:11-23 and note the two claims: the table spans "every implemented operation of this service that can answer not-found", and "Only the four operations that are still scaffolded (they answer 501) are absent".
2. Read the table at tests/all/not_found_message_wording.rs:133-302 and list its 25 operation names.
3. grep src/ for `SCAFFOLDED, NOT IMPLEMENTED` / `not_implemented`: only src/scaffolded.rs matches, so no operation of this crate is scaffolded and the exemption names nothing.
4. grep src/ops/ for `RESOURCE_NOT_FOUND_MESSAGE`: nine implemented handlers answer it and appear in no row — delete_inbound_external_link.rs:176, put_link_flows.rs:232/295, update_link_routing_rule.rs:204/236, list_link_routing_rules.rs:190, list_certificate_associations.rs:181, list_updates.rs:202, get_available_module.rs:179, get_available_module_version.rs:191, list_available_module_versions.rs:196.
5. Observe the asymmetry inside one surface: `DeleteOutboundExternalLink` is driven (line 281) while `DeleteInboundExternalLink` is not, so `DELETE /responder-gateway/{gatewayId}/inbound-external-link/{linkId}` for a pair nothing minted has its 404 wording pinned by nothing.
6. Run `cargo test -p service-com-amazonaws-rtbfabric-rtbfabric --test all not_found_message_wording`: it passes, because the only structural guard (`the_table_names_each_operation_once`) checks for duplicate rows, not for missing ones.
