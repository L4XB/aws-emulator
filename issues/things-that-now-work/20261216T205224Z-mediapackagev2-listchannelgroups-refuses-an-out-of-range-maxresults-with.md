Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackagev2-list-channel-groups-max-results-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackagev2-list-channel-groups-max-results-bound
Issue-Shape-Id: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Key: mediapackagev2|ListChannelGroups|4xx->4xx|$.ValidationExceptionType
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# ListChannelGroups refuses an out-of-range maxResults with the pagination discriminator instead of the member-bound one

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannelGroups

## Description
Cause 1 of 1: a `maxResults` outside the modelled range is refused with the right status, the right error code and the right message, but with the wrong `ValidationExceptionType`.

AWS: Smithy: `ListChannelGroups.MaxResults` targets `ListResourceMaxResults` with `@range(min: 1, max: 100)` and `@default(10)`, bound as `@httpQuery("maxResults")`; the operation declares `ValidationException` (HTTP 400, defaulted). The recorded refusal of a value above the range is a 400 `ValidationException` whose `ValidationExceptionType` is `MEMBER_MAX_VALUE` — the member-bound discriminator the model's `ValidationExceptionType` enum carries for exactly this class, beside `MEMBER_MIN_VALUE`, `MEMBER_MIN_LENGTH`, `MEMBER_MAX_LENGTH` and `MEMBER_DOES_NOT_MATCH_PATTERN`. The enum's `INVALID_PAGINATION_MAX_RESULTS` is a different class. The message was already byte-identical in the replay (fixed text plus the member path `request.maxResults` and the bound/value taken from the request), so the message is NOT the defect and must not be changed.

Emulator: answers 400 `ValidationException` with `"ValidationExceptionType": "INVALID_PAGINATION_MAX_RESULTS"`. This is deliberate rather than accidental: the service's input-validation gate special-cases the page-size member (`MAX_RESULTS_MEMBER = "maxResults"`, "to tell a refusal of the PAGE SIZE apart from a refusal of any other member carrying a declared bound") and substitutes the pagination discriminator for the member-bound one that every other `@range`-bounded member gets.

Why: `ValidationExceptionType` is the machine-readable half of this service's 400 — it is what a client branches on, since the message is prose. A caller that retries member-bound failures by clamping the offending member, and treats `INVALID_PAGINATION_*` as a token/pagination fault to be restarted from the first page, takes the wrong branch and either loops or surfaces a pagination error for a request whose page size is simply too large. It also makes one service report two different discriminators for the same rule (`@range`) depending on which member carried it.

Fix: the input-validation gate's violation -> `ValidationExceptionType` mapping in the state layer — drop the page-size special case so a `@range` violation on `maxResults` reports `MEMBER_MAX_VALUE` (and `MEMBER_MIN_VALUE` below the range) like every other bounded member. `INVALID_PAGINATION_MAX_RESULTS` should stay unused by the boundary path. Leave the message rendering (`Validation error encountered at request.maxResults: ...`) untouched.

Traces: mediapackagev2-list-channel-groups-max-results-bound#task#4, and the same cluster's #task#6. Code: services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:389 (`VALIDATION_INVALID_PAGINATION_MAX_RESULTS`) and :4094-4100 (`MAX_RESULTS_MEMBER`, read by the member-refusal builder); the gate is installed in src/service.rs:650-659 and worded at :670-695.

## Evidence
Replay, mediapackagev2-list-channel-groups-max-results-bound#task#4 (ListChannelGroups, 400 -> 400; cluster also covers #task#6):
  $.ValidationExceptionType: value_mismatch (expected 'MEMBER_MAX_VALUE', got 'INVALID_PAGINATION_MAX_RESULTS')
Everything else about the refusal matched: HTTP status 400, error code `ValidationException`, and the message body (no message key is reported as diverging).
Expected: 400 ValidationException, ValidationExceptionType = MEMBER_MAX_VALUE.
Actual:   400 ValidationException, ValidationExceptionType = INVALID_PAGINATION_MAX_RESULTS.
Source: state.rs:4094-4100 documents the page-size member as being told apart from "any other member carrying a declared bound", which is what routes it to the constant at state.rs:389.

## Steps to Reproduce
1. GET /channelGroup?maxResults=101 (any value above the modelled max of 100) with valid SigV4 credentials.
2. Observe 400 ValidationException with "ValidationExceptionType": "INVALID_PAGINATION_MAX_RESULTS"; AWS reports "MEMBER_MAX_VALUE" for the same request with the same message.
3. Repeat with maxResults=0 to see the same substitution at the other end of the range (AWS: MEMBER_MIN_VALUE).
