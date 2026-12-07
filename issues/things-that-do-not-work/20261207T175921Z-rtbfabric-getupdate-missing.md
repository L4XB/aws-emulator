Issue-Severity: HIGH
Issue-Gap-Class: missing
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# GetUpdate has no handler file at all, so reading one accepted change is unroutable even though the ledger holds it

_Filed: 2026-12-07T17:59:21Z_
_Operation: GetUpdate | Class: missing_

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetUpdate` (`GET /gateway/{gatewayId}/updates/{updateId}`) is a modelled, bound operation of this service, but the crate has NO handler file for it: `src/ops/` holds 42 handlers and `get_update.rs` is not among them. The scaffold generator declined to emit the stub and left the operation modeled-but-unwired, so it is answered by the framework's unroutable-operation path rather than by this service at all.

This is not a feature the crate never attempts: the whole ledger GetUpdate reads from is already implemented and already reported by the sibling `ListUpdates`. `crate::state::Update` stores every member `GetUpdate`'s `Update` output needs — `update_id`, `update_type`, `status`, `created_at`, and the `gateway_id`/`link_id`/`rule_id` triple that is the modelled `target` — and `record_update` is already called by `UpdateLink`, `UpdateLinkModuleFlow`, `PutLinkFlows`, `UpdateLinkRoutingRule` and `UpdateResponderGateway`, each of which answers the caller with exactly the `updateId` `GetUpdate` is addressed by. So a caller is handed an id by five operations and has no way to read the record behind it other than paging `ListUpdates`.

(The model's `Update.parameters` member is optional, so a handler can omit what the store does not retain.)

## Evidence

The operation is bound and modelled — `smithy_query(query="operation", operation="GetUpdate")`:
  "http": {"code": 200, "method": "GET", "uri": "/gateway/{gatewayId}/updates/{updateId}"}, "readonly": true
  input: gatewayId (required, @httpLabel), updateId (required, @httpLabel, pattern ^update-[a-z0-9]{1,57}$)
  output: {"update": {"target": "Update", "required": true}}
  errors: AccessDenied 403, InternalServer 500, ResourceNotFound 404, Throttling 429, Validation 400

There is no handler file — the crate itself records why:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/SKIPPED_STUBS.md:21
    "// SKIPPED: GetUpdate — shape missing from model: smithy.api#Unit"
  and the same file states what that means, at lines 11-14:
    "Note the difference from a SCAFFOLDED operation. Both answer HTTP 501, but a scaffolded op has a compile-checked typed skeleton and is in the service's `operations(...)` allow-list; an op listed here has neither, and is answered by the framework's unroutable-operation path instead."

The state the operation would read already exists and is already reported by a sibling:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:53-83
    "pub struct Update { pub update_id: String, pub gateway_id: String, pub link_id: Option<String>, pub rule_id: Option<String>, pub update_type: String, pub status: String, pub created_at: SystemTime, ... }"
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:195-218  `pub fn record_update(...) -> String` (mints the `updateId` five handlers answer with)
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/list_updates.rs:254-266  reads the same records back out through `store.updates_of_gateway(&input.gateway_id)`
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link.rs:275-292  answers `UpdateLinkOutput { link_id, status, update_id }` — the id GetUpdate is addressed by

Test coverage: tests/all/gateway_updates.rs exercises the ledger end-to-end through `ListUpdates` only (`every_accepted_change_is_recorded_and_then_commits`, line 314); no test can reach `GetUpdate` because the operation is not wired.

## Steps to Reproduce

1. Create a requester gateway (POST /requester-gateway) and a responder gateway (POST /responder-gateway), then a link between them (POST /gateway/{requesterId}/create-link) and accept it (POST /gateway/{responderId}/link/{linkId}/accept).
2. Change the link: PATCH /gateway/{requesterId}/link/{linkId} with {"timeoutInMillis": 1000}. The 200 response carries an `updateId` minted by `record_update`.
3. Read that record back: GET /gateway/{requesterId}/updates/{updateId}.
4. Observe the request is not served by this service at all (the framework's unroutable-operation path answers), instead of 200 with `{"update": {...}}` built from the stored `crate::state::Update` — while GET /gateway/{requesterId}/updates (ListUpdates) does report the very same record.
