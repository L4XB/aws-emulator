Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-lifecycle-and-not-found-errors
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-lifecycle-and-not-found-errors
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 94882af78638ad75a7f163f0d7508e6cf65580ee

# GetNetwork refuses an unresolvable networkId with ForbiddenError 403 instead of UnauthorizedError 401

> _Note: this issue was identified against the code base at commit `94882af78638ad75a7f163f0d7508e6cf65580ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Single cause (1 of 1): GetNetwork picks the wrong modeled error class — and therefore the wrong HTTP status — when it cannot serve the caller a network for the `networkId` path label.

AWS: the Wickr admin API models both classes for this read — Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json): GetNetwork GET /networks/{networkId}, errors UnauthorizedError @httpError(401) ("The request was not authenticated or the authentication credentials were invalid") and ForbiddenError @httpError(403) ("Access to the requested resource is forbidden ... even though they are authenticated"). The model does NOT state which refusal a given resolution of the label takes, so WHICH class is recorded behavior only: the recorded wire answers this read's refusal for a networkId it will not serve a network of this account for with HTTP 401 (the authentication class, UnauthorizedError). The replay reports the divergence on `status` alone (divergence_key `service=wickr|GetNetwork|status=401->403|keys=status`), i.e. the refusal's message text already matches what the recording carries — only the class/status is wrong. The message is fixed text with no variable part (it names neither the member nor the id), so nothing about the body needs to change: the same sentence must be carried by UnauthorizedError at 401.

Emulator: every refusal this read takes is hard-coded into the permission class. crate::ops::get_network::network_or_refusal maps NetworkAccess::Deleted -> ForbiddenError{message: NETWORK_GONE_MESSAGE} and NetworkAccess::Unplaceable -> ForbiddenError{message: ACCESS_DENIED_MESSAGE}, both 403, and the module doc + unit tests assert explicitly that 401 is never used (`assert_ne!(refusal.http_status(), UNAUTHORIZED_STATUS)`), so the recorded 401 is unreachable by construction.

Why: a client distinguishes the two classes. 401 tells an SDK/credential provider the request was not accepted as authenticated (refresh credentials, re-sign, and for many SDKs retry), while 403 says the identity is fine and the permission is not (do not retry; surface an IAM/permission failure). Returning 403 where AWS returns 401 makes credential-refresh and retry logic never fire and misreports the failure to the caller as a permissions problem.

Fix: the error-class selection in this operation's handler — crate::ops::get_network::network_or_refusal (the single decision site the module doc names) must select UnauthorizedError (401) for the resolution the recorded step exercises, carrying the same fixed sentence it carries today. The module doc, the in-crate unit tests (every_resolution_is_answered_in_the_class_it_decides, the_store_decides_which_resolution_the_decision_site_answers) and the boundary check crate::service::network_ownership all encode the 403-only rule and must be updated with it so the handler and its tests do not disagree.

Traces: wickr-network-lifecycle-and-not-found-errors#task#5 (GetNetwork, expected 401, got 403).

## Evidence
Replay step wickr-network-lifecycle-and-not-found-errors#task#5, operation GetNetwork, verdict=mismatch. Expected status 401 (UnauthorizedError), actual status 403 (ForbiddenError). Replay detail: "status: expected 401, got 403"; divergence_key "service=wickr|GetNetwork|status=401->403|keys=status" — `keys=status` means the status is the only diverging key, so the refusal's message text matches the recording and only the error class/status is wrong. Code: services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs lines 257-273 return ForbiddenError for both NetworkAccess::Deleted (NETWORK_GONE_MESSAGE = "Network not found") and NetworkAccess::Unplaceable (ACCESS_DENIED_MESSAGE = "Access Denied"); lines 280-287 and 409-414 assert 403 and explicitly assert the 401 class is never used. Model: UnauthorizedError @httpError(401) and ForbiddenError @httpError(403) are both modeled errors of GetNetwork.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture wickr-network-lifecycle-and-not-found-errors, step task#5: GET /networks/{networkId} for a networkId the store cannot serve a network of this account for (the lifecycle fixture's deleted/not-found network id).
3. Observe the response status: the emulator answers 403 with a ForbiddenError body; the recorded wire answers 401 (UnauthorizedError) with the same fixed sentence.
