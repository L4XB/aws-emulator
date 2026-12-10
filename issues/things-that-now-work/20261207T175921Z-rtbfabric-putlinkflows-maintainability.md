Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# The bound on one link's flow modules is applied twice, in PutLinkFlows and UpdateLinkModuleFlow, so the two copies can drift

_Filed: 2026-12-07T17:59:21Z_
_Operation: PutLinkFlows | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`FLOW_MODULES_PER_LINK_QUOTA` is a property of the link, and `put_link_flows.rs` says so in as many words — yet both handlers that write a link's flow configuration inline their own copy of the comparison, the error variant and the message rendering. Nothing in `crate::state` states this bound's application once, unlike every other bound of this crate: the per-resource tag bound has `tag_count_within_quota` (one function, called by `TagResource` and by all four creates), the client-token record bound has `client_token_quota_refusal`, and the `@idempotencyToken` mismatch refusal has `token_mismatch_refusal`. The two copies here can drift in the comparison (`>` vs `>=`), in the error shape, or in the wording, and only one of them is pinned by a test.

The fix is the crate's own existing pattern: one `flow_modules_within_quota(stated: usize) -> Result<(), String>` beside `tag_count_within_quota`, called by both handlers. Every response and every existing test stays byte-for-byte identical.

## Evidence

The crate states the bound belongs to the link, not to the operation:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/put_link_flows.rs:253-255
    "// It is the same bound, with the same wording,
     // that `UpdateLinkModuleFlow` holds a link's module flow to: what one link
     // may hold is a property of the link, not of the operation that fills it."

Copy 1 — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/put_link_flows.rs:268-278:
    "if stated_modules > crate::state::FLOW_MODULES_PER_LINK_QUOTA {
         return Err(PutLinkFlowsErrorModeled::ServiceQuotaExceededException(
             ServiceQuotaExceededException {
                 message: format!(
                     \"this emulator holds a limit of {} modules in a link's module flow\",
                     crate::state::FLOW_MODULES_PER_LINK_QUOTA
                 ),"

Copy 2 — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link_module_flow.rs:263-275:
    "if input.modules.len() > crate::state::FLOW_MODULES_PER_LINK_QUOTA {
         return Err(
             UpdateLinkModuleFlowErrorModeled::ServiceQuotaExceededException(
                 ServiceQuotaExceededException {
                     message: format!(
                         \"this emulator holds a limit of {} modules in a link's module flow\",
                         crate::state::FLOW_MODULES_PER_LINK_QUOTA
                     ),"

The one-application pattern this crate already uses for every other bound:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/tagging.rs:61-77
    "/// The one application of [`TAGS_PER_RESOURCE_QUOTA`] ...
     /// The bound is a property of the RESOURCE rather than of one operation, so every call
     /// that writes a record's `tags` map is held to it
     pub fn tag_count_within_quota(resulting_tags: usize) -> Result<(), String> {"

Test coverage: tests/all/link_module_flow.rs:793 `a_flow_is_taken_up_to_the_bound_on_one_links_modules_and_refused_past_it` pins copy 2 at the bound and one past it, asserting 402 / ServiceQuotaExceededException and the exact message (lines 812-829). A grep for "modules in a link" across tests/all finds no match for copy 1, so PutLinkFlows' copy of the same bound is unpinned — which is exactly how the two drift.

## Steps to Reproduce

1. Read src/ops/put_link_flows.rs:253-278 and src/ops/update_link_module_flow.rs:263-275 side by side: the same comparison against `crate::state::FLOW_MODULES_PER_LINK_QUOTA` and the same message rendering appear twice.
2. Read src/state/tagging.rs:61-77 and src/state/idempotent_creates.rs:124-128: every other bound of this crate is applied through one named function in `crate::state`.
3. Grep tests/all for "modules in a link": only tests/all/link_module_flow.rs covers one of the two copies, so a change to either copy alone keeps the suite green.
