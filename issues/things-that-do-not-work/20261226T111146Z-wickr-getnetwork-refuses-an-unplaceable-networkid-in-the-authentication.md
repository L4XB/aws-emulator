Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-create-and-validation
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-create-and-validation
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 67b362fd8aea3ab621d96854b08c1f87655c0937

# GetNetwork refuses an unplaceable networkId in the authentication class (401) instead of the permission class (403)

> _Note: this issue was identified against the code base at commit `67b362fd8aea3ab621d96854b08c1f87655c0937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Cause 1 of 1: GetNetwork answers a well-formed `networkId` that the store cannot place as a network of this account with the AUTHENTICATION class `UnauthorizedError` (HTTP 401) instead of the PERMISSION class `ForbiddenError` (HTTP 403).

AWS: a GET of /networks/{networkId} whose label is a valid NetworkId (Smithy: GetNetwork.networkId @length 8..8, @pattern ^[0-9]{8}$, @httpLabel, required) but which names no network the caller can be shown to own is refused as a permission denial — `ForbiddenError`, which the model declares with @httpError(403) ("Access to the requested resource is forbidden ... the authenticated user does not have the necessary permissions"). The caller's credentials were ACCEPTED, so the refusal is not an authentication failure; `UnauthorizedError` @httpError(401) is modelled for "the request lacks valid authentication credentials or the credentials have expired", which is not this case. The recorded response for this step is status 403. The body is the denial error with its fixed sentence "Access Denied" — entirely fixed text with no variable part: it names neither the member nor the submitted id, so it discloses nothing about whether a network holds that id. The emulator's own state module states the same rule (services/service-com-amazonaws-wickr-wickradminapi/src/state.rs, ACCESS_DENIED_MESSAGE: "One sentence, and one class around it - the permission class - wherever the denial is taken ... The caller's credentials were accepted in both, so neither is an authentication refusal").

Emulator: the replayed step returned status 401 where the fixture recorded 403 (divergence detail: "status: expected 403, got 401"), i.e. the refusal is serialized as `UnauthorizedError` (401) rather than `ForbiddenError` (403). The handler's decision site maps the `NetworkAccess::Unplaceable` resolution to `UnauthorizedError`, contradicting both the recording and the crate's own state-module contract; only the deleted-network resolution is answered in the permission class.

Why: a client relying on AWS's behavior reads 401 as "my credentials are bad/expired". AWS SDKs and middleware treat 401 differently from 403 — credentials are re-resolved, tokens refreshed, and the call retried — so an application probing a networkId it does not own will loop on credential refresh and surface a bogus authentication error instead of the access denial AWS returns. Error-class branching on ForbiddenError/UnauthorizedError also takes the wrong arm.

Fix: the GetNetwork handler's refusal-selection function — the `NetworkAccess::Unplaceable` arm of `network_or_refusal` must select the permission class (ForbiddenError, 403) with the store's denial sentence, matching the deleted-network arm's class and the state module's documented single-class rule; the module documentation in that file asserting the authentication class for this resolution must be corrected with it.

Traces: wickr-network-create-and-validation#task#3 (GetNetwork, expected 403, got 401).

## Evidence
Fixture wickr-network-create-and-validation, step task#3, operation GetNetwork.
Expected (recorded AWS): HTTP 403, modelled error shape ForbiddenError (Smithy @httpError(403)), message "Access Denied" (fixed text; no request- or state-derived parts).
Actual (emulator): HTTP 401, the authentication-class UnauthorizedError (Smithy @httpError(401)).
Replay detail: "status: expected 403, got 401" (divergence_key service=wickr|GetNetwork|status=403->401|keys=status), verdict mismatch, 1 affected step.
Source: services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs, `network_or_refusal`, `NetworkAccess::Unplaceable` arm returns GetNetworkErrorModeled::UnauthorizedError; services/service-com-amazonaws-wickr-wickradminapi/src/state.rs documents ACCESS_DENIED_MESSAGE as travelling in the permission class wherever the denial is taken.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture wickr-network-create-and-validation.
2. At step task#3 the fixture issues GET /networks/{networkId} with a well-formed 8-digit NetworkId that the store cannot place as a network of this account (never minted by a CreateNetwork in the fixture).
3. Observe the response status: the emulator answers 401 with UnauthorizedError; the recording expects 403 with ForbiddenError and the fixed message "Access Denied".
