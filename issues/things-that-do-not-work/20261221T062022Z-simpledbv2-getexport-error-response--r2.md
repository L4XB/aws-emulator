Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# A 2009-04-15 query request that names no Action is never claimed, so this API's own MissingAction refusal is unreachable and the client gets the modelled envelope

_Filed: 2026-12-21T06:20:22Z_
_Operation: GetExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate serves the unmodelled Amazon SimpleDB 2009-04-15 query API on the `sdb` endpoint's root path beside the modelled `/v2/*` operations, and it publishes a refusal for a request that carries no `Action` field at all: `envelope::missing_action()` (`MissingAction`, 400, "No action was supplied with this request."), which `SimpleDbQueryApi::answer` returns when the action is empty.

That branch can never run. The claim predicate `addresses_query_api` answers `false` for an action-less request BEFORE it looks at anything else — before the root-path signal and before the `Version` signal — so `override_operation` never names a surface for it. `SimpleDbQueryApi::serve` is only ever reached through `override_operation` (directly, or through `SignatureVersion2Surface::run`, which also sits behind the same `addresses_query_api` gate in `service.rs`), so the `action.is_empty()` arm in `answer` and `envelope::missing_action()` are dead code: no request on any wire can reach them.

What the client gets instead is the refusal this crate exists to keep off this wire. With no surface named, the generated routing table resolves `POST /` to nothing (the three modelled operations are bound under `/v2/`), `override_routing_error` returns `None`, and `QueryApiRefusalDefinition::routing_error_response` forwards to the wrapped generated definition — whose own comment justifies that forwarding with the claim that "this renderer is reached only by a request that is NOT this API's". A `POST /` carrying `Version=2009-04-15` and this endpoint's own routing key plainly IS this API's request, yet it is rendered by the modelled `restJson1` renderer (per `service.rs`: "rest -> 501"), not in the `<Response><Errors><Error><Code>MissingAction</Code>` document the crate states every refusal of this wire must carry — the exact failure mode `framework_refusal.rs` was written for ("a refusal stated in the modelled `/v2/*` surface's JSON envelope is not an error such a client can read at all").

This is a different gap from the already-fixed credential-envelope issue (20261215T105616Z): that one was about a request the router DID claim and refuse on its credential; this one is about a request of this API that is never claimed at all, so no seam of the crate ever sees it.

## Evidence

The claim predicate bails on an action-less request before any other signal — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:151-164:
```
pub fn addresses_query_api(req: &RtRequest) -> bool {
    let parameters = QueryParameters::of(req);
    let Some(action) = named_action(&parameters) else {
        return false;
    };
    if !addresses_the_root_path(req) {
        return false;
    }
    if !::service_common::query_wire_form::names_no_service(req) {
        return true;
    }
    let version = parameters.value(VERSION_PARAMETER);
    version == Some(API_VERSION) || published_action(action).is_some()
}
```
with `named_action` filtering an absent or empty value — sdb_query_api.rs:181-186:
```
fn named_action(parameters: &QueryParameters) -> Option<&str> {
    parameters
        .value(ACTION_PARAMETER)
        .map(str::trim)
        .filter(|action| !action.is_empty())
}
```
The other side, in the same file — the refusal this API publishes for exactly that request, now unreachable (sdb_query_api.rs:270-272):
```
        if action.is_empty() {
            return Err(envelope::missing_action());
        }
```
and its definition — src/service/sdb_query_api/envelope.rs:98-105:
```
/// The refusal for a request that named no action at all.
pub fn missing_action() -> QueryApiError {
    QueryApiError {
        status: CLIENT_ERROR_STATUS,
        code: "MissingAction",
        message: "No action was supplied with this request.".to_string(),
    }
}
```
The rule the claim predicate's own doc states, which this case breaks — sdb_query_api.rs:142-145: "One signal for WHOSE, and only where it is needed. A request whose routing key NAMES this endpoint is this endpoint's however it spells its action: this endpoint carries this API beside the modelled operations, so an action neither of them has is this API's own `InvalidAction` to state."

The renderer that then answers it, delegated on a premise this case falsifies — src/service/sdb_query_api/framework_refusal.rs:159-167:
```
    /// Left with the wrapped definition: a request addressed to this API is named an
    /// operation by [`crate::service::EmulatedService::override_operation`] — ...
    /// so this renderer is reached
    /// only by a request that is NOT this API's, and the generated rendering is that
    /// request's own.
    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }
```
and what that rendering is for this service — src/service.rs:236-241: "Returning `None` renders the protocol-correct default for this service's envelope (query -> 400 InvalidAction text/xml, awsJson -> 404, rpcv2Cbor -> 404, rest -> 501)", with `override_routing_error` returning `None`; this service answers `restJson1` (OPERATIONS.md:10: "- **Protocol:** `restJson1`").

Why that document is wrong on this wire — src/service/sdb_query_api/framework_refusal.rs:6-9: "a refusal belongs to the WIRE the request arrived on: a client of the 2009-04-15 API parses every answer with the query/XML parser, so a refusal stated in the modelled `/v2/*` surface's JSON envelope is not an error such a client can read at all — it is a parse failure, and the code never reaches the client's error branch."

Test coverage: the rule is pinned by `tests/all/simpledb_query_api.rs:1283-1324` (`a_request_that_names_this_endpoint_reaches_this_api`), whose rows cover an unknown action, no version, a foreign version and an unserved action — and no row at all for a request that names NO action; `MissingAction` appears nowhere in this crate's tests (grep for `MissingAction` matches only `envelope.rs:102` and `sdb_query_api.rs:271`).

## Steps to Reproduce

1. Assemble the router with this service mounted (e.g. the crate's `simpledb_query_api::emulator`).
2. Send `POST /` with `content-type: application/x-www-form-urlencoded` and body `Version=2009-04-15&DomainName=a-domain` — a 2009-04-15 request that states this API's version but names no `Action` — addressed so the routing key names this endpoint (host `sdb.us-east-1.amazonaws.com`, or a SigV4 scope naming `sdb`).
3. `addresses_query_api` returns false at `let Some(action) = named_action(&parameters) else { return false; }` (sdb_query_api.rs:153-155), so `override_operation` returns `None` and neither query-API surface is reached.
4. The generated routing table binds no `POST /` (the modelled routes are under `/v2/`), `override_routing_error` returns `None`, and `QueryApiRefusalDefinition::routing_error_response` forwards to the generated renderer.
5. Observe the answer is the modelled restJson1 rendering of an unroutable request (per service.rs:239, `rest -> 501`), not `400` with `<?xml version="1.0"?><Response><Errors><Error><Code>MissingAction</Code><Message>No action was supplied with this request.</Message>...` as `text/xml`, which is the refusal `envelope::missing_action()` and `answer()` state for this request.
6. Confirm the dead branch: no input can make `answer()` observe an empty `action`, because every path into `serve` passes through `addresses_query_api`.
