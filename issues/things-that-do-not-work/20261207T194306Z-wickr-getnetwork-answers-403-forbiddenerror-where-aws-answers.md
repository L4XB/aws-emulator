Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-lifecycle-and-not-found-errors
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-lifecycle-and-not-found-errors
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Commit: dbf4bbc9dedd9da300a8a2db43aae88e11a37b08

# wickr GetNetwork answers 403 ForbiddenError where AWS answers 401 UnauthorizedError

> _Note: this issue was identified against the code base at commit `dbf4bbc9dedd9da300a8a2db43aae88e11a37b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Cause 1 of 1: GetNetwork refuses an unresolvable networkId in the wrong HTTP error class.

AWS: Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json) binds GetNetwork to GET /networks/{networkId} (success 200) with networkId @length 8..8 @pattern ^[0-9]{8}$, and models both com.amazonaws.wickr#UnauthorizedError (httpError 401 — "The request was not authenticated or the authentication credentials were invalid") and com.amazonaws.wickr#ForbiddenError (httpError 403 — "the authenticated user does not have the necessary permissions ... even though they are authenticated"); both carry a single optional `message` member (GenericString, pattern ^[\S\s]*$). The model does not say which class a GetNetwork for a networkId the caller cannot be served is answered in, so this is recorded behavior only: the recorded wire answers this GetNetwork with HTTP 401 (the UnauthorizedError class). The replayed step reports the status as the ONLY diverging key, so the body's fixed sentence the emulator emits for this refusal matches the recording — the message text of this refusal is entirely fixed text (it names neither the member, nor the networkId, nor the account, and so carries no value taken from the request or from state); only the status line, and with it the error class the client sees, differs.

Emulator: the same step is answered HTTP 403 (detail: "status: expected 401, got 403"). The emulator classifies the refusal in the permission class by design: services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs matches crate::state::network_access and returns GetNetworkErrorModeled::ForbiddenError for BOTH NetworkAccess::Deleted (message crate::state::NETWORK_GONE_MESSAGE, state.rs:272) and NetworkAccess::Unplaceable (message crate::state::ACCESS_DENIED_MESSAGE, state.rs:265), and its module doc (get_network.rs:26-32) asserts outright that such an id "is therefore never answered in the authentication class (UnauthorizedError, 401)". The pre-operation boundary check crate::service::network_ownership refuses a label that is not a NetworkId in the same 403 class. The recording contradicts that reading for the case this fixture exercises.

Why: a client that branches on the HTTP status or on the modeled error shape gets the wrong branch. 401 means "re-authenticate": SDKs, credential providers and retry wrappers treat an UnauthorizedError as a credentials problem (refresh the credential/role chain and retry), while a 403 ForbiddenError is a permanent authorization failure that is surfaced to the operator as a missing IAM permission. An integration written against AWS therefore never takes its re-authentication path against this emulator, and error handling keyed on the modeled UnauthorizedError shape never matches, so the lifecycle path this fixture walks (reading a network the account cannot be served) fails differently than it does on AWS.

Fix: the GetNetwork handler's refusal classification — the NetworkAccess match arms in services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs (and the shared boundary check crate::service::network_ownership that refuses the label in front of it) must answer this case in the authentication class, GetNetworkErrorModeled::UnauthorizedError at HTTP 401, keeping the same fixed sentence the recording carries. The module documentation that states the opposite rule must move with it so the two cannot drift.

Traces: wickr-network-lifecycle-and-not-found-errors#task#5 (expected 401, actual 403; divergence_key service=wickr|GetNetwork|status=401->403|keys=status). No open issue mentions wickr (list_existing_issues query 'wickr' returns none), so this is net-new.

## Evidence
Replay of fixture `wickr-network-lifecycle-and-not-found-errors`, step `task#5`, operation GetNetwork, verdict mismatch.
- Expected (recorded AWS): HTTP 401, the modeled com.amazonaws.wickr#UnauthorizedError class (httpError 401), body carrying its fixed message text.
- Actual (emulator): HTTP 403, the modeled com.amazonaws.wickr#ForbiddenError class (httpError 403).
- detail: "status: expected 401, got 403"; diverging keys: status only (the body sentence matched, so the error class is the whole divergence).
- Source of the 403: ops/get_network.rs returns ForbiddenError for NetworkAccess::Deleted (state.rs NETWORK_GONE_MESSAGE) and NetworkAccess::Unplaceable (state.rs ACCESS_DENIED_MESSAGE); get_network.rs:26-32 documents 401 as unreachable for this operation.

## Steps to Reproduce
1. Replay the wire fixture `wickr-network-lifecycle-and-not-found-errors` against the emulator.
2. Let the fixture walk its network lifecycle to step `task#5`, a GET /networks/{networkId} (GetNetwork) for a networkId the store cannot serve the caller.
3. Observe the response status: the emulator answers 403 with the modeled ForbiddenError; the recording has HTTP 401 with the modeled UnauthorizedError and the same fixed message sentence.
