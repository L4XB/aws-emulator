Issue-Source: trace-sweep-divergence
Issue-Trace: rtbfabric-requester-gateway-lifecycle-and-tags
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rtbfabric-requester-gateway-lifecycle-and-tags
Issue-Shape-Id: com.amazonaws.rtbfabric#RTBFabric
Issue-Key: rtbfabric|CreateRequesterGateway|2xx->2xx|$.domainName
Issue-Key: rtbfabric|GetRequesterGateway|2xx->2xx|$.createdAt
Issue-Key: rtbfabric|GetRequesterGateway|2xx->2xx|$.domainName
Issue-Key: rtbfabric|GetRequesterGateway|2xx->2xx|$.updatedAt
Issue-Key: rtbfabric|DeleteRequesterGateway|2xx->2xx|$.status
Issue-Key: rtbfabric|GetRequesterGateway|4xx->4xx|$.message
Issue-Commit: e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2

# Requester gateway lifecycle answers diverge: announced host, timestamp precision, delete status and deleted-gateway not-found

> _Note: this issue was identified against the code base at commit `e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRequesterGateway

## Description
Replaying the requester-gateway lifecycle fixture against the emulator produces FOUR independent defects on the same surface (create -> read -> delete -> read-after-delete). All four must be closed before this issue is submitted.

Cause 1 of 4 — the gateway's `domainName` announces a host the emulator does not serve (CreateRequesterGateway, and every read that echoes the stored record).
AWS: Smithy: CreateRequesterGateway output member `domainName` (DomainName, @length 1..255, pattern ^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)(?:\.(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?))+$) is "The domain name of the requester gateway" — a name the client is expected to reach the gateway on. Recorded behavior only for the exact label layout; the requirement is that the announced name resolve to the endpoint that served the call.
Emulator: it returns a name under the real AWS regional zone — shape `<gatewayId>.rtbfabric.<region>.amazonaws.com` — built unconditionally by `crate::state::gateway_domain_name` and stored on the record at create time. The replay verdict is `host_not_own` on `$.domainName`: the emulator announced an address other than the one it is reached on.
Why: a client that takes `domainName` from the response and connects to it leaves the emulator entirely — it resolves a public AWS name (or fails to resolve at all), so no bid traffic ever reaches the emulated gateway and the whole gateway surface is unusable past the control-plane call.
Fix: the create handler's construction of the stored record, i.e. the domain-name helper it calls, must derive the announced host from the endpoint the request arrived on rather than hard-coding the AWS suffix; the reads then echo the corrected record.
Traces: rtbfabric-requester-gateway-lifecycle-and-tags#task#4 (CreateRequesterGateway) and the same field on rtbfabric-requester-gateway-lifecycle-and-tags#task#5 / #task#11 (GetRequesterGateway reading the record back). Code: src/ops/create_requester_gateway.rs:252, src/state.rs:1174-1179.

Cause 2 of 4 — GetRequesterGateway serializes `createdAt` / `updatedAt` with sub-millisecond precision.
AWS: Smithy: GetRequesterGatewayResponse.createdAt / .updatedAt target smithy.api#Timestamp with no @timestampFormat, so restJson1's default epoch-seconds applies; AWS emits epoch seconds carrying at most millisecond precision. Recorded behavior only: the fixture does not assert the clock reading, only the field's shape, and the emulator's value is rejected against that shape.
Emulator: both members come out as a full-precision float straight off `SystemTime` (e.g. seven fractional digits, `...123.0650606`), which is not the numeric shape the recording carries. Hypothesis: `crate::state::timestamp` converts `SystemTime` with `DateTime::from` and the serializer writes every fractional digit it holds.
Why: a client that formats or compares these timestamps (or re-serializes them for a checksum/ETag-style comparison) sees a value AWS never emits; strict decoders that expect at most millisecond resolution round-trip it differently from AWS.
Why this is not a per-run clock difference: the fixture does not assert the instant (expected is `<shaped-not-asserted>`); the divergence is the serialized form, which is the same on every run.
Fix: the timestamp helper the gateway reads go through, or the read handler's serialization of those two members, must truncate to the precision AWS emits.
Traces: rtbfabric-requester-gateway-lifecycle-and-tags#task#5 (and #task#11). Code: src/state.rs:1129-1132.

Cause 3 of 4 — DeleteRequesterGateway reports a terminal status instead of the pending one.
AWS: Smithy: DeleteRequesterGateway output member `status` (RequesterGatewayStatus, required) with values including PENDING_DELETION and DELETED; the operation is the control-plane accept of an asynchronous teardown. Recorded response: HTTP 200 with `status` = "PENDING_DELETION".
Emulator: HTTP 200 with `status` = "DELETED". The handler removes the record synchronously (`store.release_requester_gateway`) and then reports DELETED because "the record is gone, so nothing further is owed on it".
Why: a client that polls for the deletion to complete, or that branches on PENDING_DELETION before treating the gateway as gone, never observes the pending state at all; waiters written against AWS see a status transition that cannot occur and anything asserting the accept-then-settle sequence breaks.
Fix: the DeleteRequesterGateway handler and the gateway record's lifecycle in state — the delete should mark the record PENDING_DELETION with a settle time and let the clock move it to DELETED, as the create already does for PENDING_CREATION -> ACTIVE, rather than deleting the record inside the request.
Traces: rtbfabric-requester-gateway-lifecycle-and-tags#task#12. Code: src/ops/delete_requester_gateway.rs:164-179.

Cause 4 of 4 — GetRequesterGateway on a deleted gateway answers the generic not-found text instead of naming the deleted gateway.
AWS: Smithy: GetRequesterGateway error ResourceNotFoundException (HTTP 404, required member `message`). Recorded response: HTTP 404 with message "Gateway with id: <gatewayId> is deleted" — fixed text "Gateway with id: " and " is deleted", with the gateway id taken from the request path; AWS distinguishes a gateway it knows was deleted from an id it never minted.
Emulator: HTTP 404 with the service-wide constant "The requested resource was not found." (`crate::state::RESOURCE_NOT_FOUND_MESSAGE`), which names neither the resource nor its id, because the record was already dropped by the delete (Cause 3) and every not-found path of the crate shares one string.
Why: a client cannot tell "this gateway was deleted" from "no such gateway", so idempotent cleanup and delete-then-confirm flows that key on the deleted wording mis-classify the refusal.
Fix: the gateway read's not-found path plus the state that must survive a delete for it (see Cause 3) — a tombstoned record lets the read word the 404 as AWS does; the service-wide constant stays for ids that were never minted.
Note: the open issue 20261208T074838Z-rtbfabric-deleteinboundexternallink-error-response concerns which operations the not-found census drives and asserts the single-wording rule as correct; it does NOT cover this divergence, which is that the wording itself is wrong for a deleted gateway.
Traces: rtbfabric-requester-gateway-lifecycle-and-tags#task#13. Code: src/state.rs:184-197.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture rtbfabric-requester-gateway-lifecycle-and-tags:

1. task#4 CreateRequesterGateway — expected/actual HTTP 200; `$.domainName`: host_not_own (expected '<shaped-not-asserted>', got 'rtb-gw-0000000000000001.rtbfabric.us-west-2.amazonaws.com'). The emulator announced a host other than the one it is reached on.
2. task#5 GetRequesterGateway (also task#11) — expected/actual HTTP 200; `$.createdAt`: value_mismatch (expected '<shaped-not-asserted>', got 1796841123.0650606); `$.updatedAt`: value_mismatch (expected '<shaped-not-asserted>', got 1796841123.5650606); `$.domainName`: host_not_own.
3. task#12 DeleteRequesterGateway — expected/actual HTTP 200; `$.status`: value_mismatch (expected 'PENDING_DELETION', got 'DELETED').
4. task#13 GetRequesterGateway — expected/actual HTTP 404; `$.message`: value_mismatch (expected 'Gateway with id: rtb-gw-0000000000000001 is deleted', got 'The requested resource was not found.'). The recorded id is the one the request addressed; the fixed text is "Gateway with id: " + <id> + " is deleted".

Supporting code: src/state.rs:1174-1179 (`gateway_domain_name` formats `{gateway_id}.rtbfabric.{region}.amazonaws.com`), src/state.rs:1130 (`timestamp` = `DateTime::from(SystemTime)`), src/ops/delete_requester_gateway.rs:164-179 (record released synchronously, status DELETED), src/state.rs:197 (one not-found string for the whole service).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `rtbfabric-requester-gateway-lifecycle-and-tags` from trace set simparity-wire-aws-v1.
2. POST /requester-gateway with a valid vpcId/subnetIds/securityGroupIds/clientToken (step task#4) and read `domainName` from the 200 response: it is a `*.rtbfabric.<region>.amazonaws.com` name, not a host the emulator serves.
3. GET /requester-gateway/{gatewayId} (step task#5) and inspect `createdAt`/`updatedAt`: epoch seconds with sub-millisecond fractional digits.
4. DELETE /requester-gateway/{gatewayId} (step task#12): the 200 response carries status "DELETED" where AWS answers "PENDING_DELETION".
5. GET /requester-gateway/{gatewayId} again (step task#13): HTTP 404 with message "The requested resource was not found." where AWS answers "Gateway with id: <gatewayId> is deleted".
