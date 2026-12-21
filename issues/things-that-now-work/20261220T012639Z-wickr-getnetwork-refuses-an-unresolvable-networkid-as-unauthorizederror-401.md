Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-create-and-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-create-and-validation
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 7127cd8f7086e88edbf66f14bca3b67710ab4829

# GetNetwork refuses an unresolvable networkId as UnauthorizedError 401 instead of ForbiddenError 403

> _Note: this issue was identified against the code base at commit `7127cd8f7086e88edbf66f14bca3b67710ab4829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Cause 1 of 1: the refusal CLASS wickr GetNetwork uses for a well-formed `networkId` that resolves to no network of the calling account.

AWS: a GET of /networks/{networkId} for a well-formed 8-digit id (NetworkId: @length 8..8, @pattern ^[0-9]{8}$) that names no network the caller can be shown to own is refused in the PERMISSION class — HTTP 403 with error code `ForbiddenError` (Smithy: GetNetwork errors include ForbiddenError @httpError(403) and UnauthorizedError @httpError(401); ForbiddenError doc: "Access to the requested resource is forbidden ... the authenticated user does not have the necessary permissions ... even though they are authenticated", UnauthorizedError doc: "The request was not authenticated or the authentication credentials were invalid"). The recorded wire confirms this: the request IS authenticated (sigv4 credentials were accepted on the preceding steps of the same fixture, which created and read a network successfully), so the refusal is about permission on the resource, not about authentication. The model does not say WHICH case takes which class, so which class an unresolvable id takes is recorded behavior only: the recording shows 403. The message is the fixed sentence "Access Denied" with no variable part — it names neither the member nor the id, so nothing in it comes from the request or from state; only the status and error code diverge.

Emulator: the same step is answered with HTTP 401 and `UnauthorizedError`. crate::state::ComAmazonawsWickrWickradminapiState::network_access maps an id the store never minted to NetworkAccess::Unplaceable, and GetNetwork's single decision site deliberately selects UnauthorizedError (401) with ACCESS_DENIED_MESSAGE for that variant, reserving ForbiddenError (403) for the Deleted variant. The body text matches the recording ("Access Denied"); only the class is wrong (replay detail: "status: expected 403, got 401", keys=status).

Why: 401 and 403 are not interchangeable to a client. An SDK/HTTP client that sees 401 treats the call as an authentication failure — it refreshes or re-signs credentials and retries, or surfaces "your credentials are invalid/expired" — when AWS is in fact telling it, authoritatively, that these valid credentials have no access to that network. Code that distinguishes "re-authenticate" from "this id is not yours / does not exist" (credential-refresh wrappers, permission-probing, test suites asserting ForbiddenError) takes the wrong branch, and retry-on-401 loops re-sign and re-send a request that can never succeed. Error-code matching on `ForbiddenError` never fires.

Fix: the GetNetwork handler's refusal-class selection — the single decision site `network_or_refusal` in the wickr service crate's ops/get_network.rs, which maps NetworkAccess::Unplaceable to UnauthorizedError; the Unplaceable arm must take the permission class (ForbiddenError, 403) with the same fixed "Access Denied" sentence, matching the boundary denial in crate::service::network_ownership. The crate's in-file table test and the get_network_refusal_class_by_resolution / get_network_refusal_class_invariants suites encode the current 401 expectation and must be updated with it.

Traces: wickr-network-create-and-validation#task#3 (GetNetwork, expected 403, got 401).

## Evidence
Replay cluster divergence_key=service=wickr|GetNetwork|status=403->401|keys=status, verdict=mismatch.
Expected (recorded AWS): HTTP 403, error code ForbiddenError, message "Access Denied" (entirely fixed text; no request- or state-derived parts).
Actual (emulator): HTTP 401, error code UnauthorizedError, message "Access Denied".
Detail: "status: expected 403, got 401" — only the status/error class diverges; the message matches.
Source of the behavior: services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs lines 253-269 (network_or_refusal: NetworkAccess::Unplaceable -> UnauthorizedError) and src/state.rs lines 768-774 (network_access -> Unplaceable for an id the store never minted) with ACCESS_DENIED_MESSAGE at src/state.rs line 271.
Model: smithy_query(query="operation", operation="GetNetwork") on services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json — errors ForbiddenError(403), UnauthorizedError(401); http GET /networks/{networkId}, success 200.

## Steps to Reproduce
1. Replay fixture wickr-network-create-and-validation against the emulator (replay_wire_corpus).
2. Step task#3 issues GET /networks/{networkId} with a well-formed 8-digit networkId that the emulator's store has never minted (no network of this account resolves for it), using credentials the earlier steps of the same fixture already used successfully.
3. Observe the response status is 401 with error code UnauthorizedError; the recorded AWS response for that step is 403 with error code ForbiddenError and the same "Access Denied" message.
