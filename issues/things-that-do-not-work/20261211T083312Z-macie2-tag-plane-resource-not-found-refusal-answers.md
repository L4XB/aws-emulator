Issue-Source: trace-sweep-divergence
Issue-Trace: macie2-tagging-never-created-custom-data-identifier-not-found
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: macie2-tagging-never-created-custom-data-identifier-not-found
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2|UntagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Trace-Services: com.amazonaws.macie2#Macie2
Issue-Commit: 61bc67fffe17c4bc6418242f087337193a7145dd

# macie2 tag-plane resource-not-found refusal answers HTTP 400 instead of 404

> _Note: this issue was identified against the code base at commit `61bc67fffe17c4bc6418242f087337193a7145dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
ONE cause, in the shared resource-tagging refusal that macie2's tag-plane operations return when a well-formed `resourceArn` resolves to no resource of the addressed region. The refusal carries the right error code and the right message (the replay asserts no body divergence at all), but it is stamped with HTTP status 400 where AWS answers 404, so the response is a not-found reported in the status class of a bad request.

Cause 1 of 1: UntagResource against an ARN that names a custom data identifier that was never created returns HTTP 400 instead of HTTP 404 (fixture macie2-tagging-never-created-custom-data-identifier-not-found, step task#3).
  AWS: Smithy: UntagResource is DELETE /tags/{resourceArn} with success code 204; input members `resourceArn` (@httpLabel, required) and `tagKeys` (@httpQuery "tagKeys", required); the operation itself declares `errors: []`, but the service models ResourceNotFoundException with `@httpError 404` and a single `message` member ("Provides information about an error that occurred because a specified resource wasn't found."), and macie2's ValidationException is the 400-class shape. The addressed-resource-absent class is therefore a 404 class in this model, not a 400 class. For the wire envelope the recording is the authority: recorded behavior only — a DELETE /tags/{resourceArn} whose ARN is syntactically an ARN but names no resource of the addressed region is answered HTTP 404, and the recorded body's error code and message are exactly what the emulator already emits (the replay reports no divergence on any body member or header, only on the status). The fixed text of that message is the tag-plane's own not-found sentence; its variable part is the resourceArn taken from the request. Nothing about the status depends on which resource type the ARN names or on whether Macie was ever enabled in the region — the resolution either finds a resource or it does not.
  Emulator: the same error code and the same message, but HTTP 400. The handler refuses the unresolvable ARN with `crate::scaffolded::Scaffolded::tagged_resource_not_found()`, whose `http_status()` delegates to the shared `service_common::tagging_refusal::TaggingRefusal::not_found()` status, and that status is 400. The crate's own tests pin the wrong value (they assert `status, 400` for "an ARN naming no resource of this region" and for "a call in a region that holds no such resource"), so the defect is encoded in the fixtures of the crate as well as in the code.
  Why: a client cannot distinguish "you addressed something that does not exist" from "your request was malformed". SDK and application error handling keyed on the HTTP status — 404 branches that create-then-tag, idempotent delete/untag paths that treat 404 as already-gone, and retry/classification middleware that treats 4xx subclasses differently — take the wrong branch or surface a validation failure to the user for a request that was perfectly well formed. Because the body is already correct, the mismatch is invisible to anything that reads only the message, which makes it worse: the status and the body disagree about the error class.
  Fix: the status mapping of the shared tag-plane not-found refusal — `TaggingRefusal::not_found()`'s `http_status()`, reached for macie2 through `Scaffolded::Tagging` — must be 404, not 400. The malformed-ARN refusal (`Scaffolded::malformed_resource_arn()`) stays 400: only the resolved-to-nothing case is a 404. The other macie2 tag-plane operations that return the same refusal (TagResource, ListTagsForResource) share this status and change with it, and the crate's UntagResource tests that assert 400 for the not-found rows must be re-pinned to 404.
  Traces: macie2-tagging-never-created-custom-data-identifier-not-found#task#3.

Related open issue, which does NOT cover this: `20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md` — that issue is about message WORDING on 400 responses whose status is already correct (its TagResource cause is a missing-required-member 400 that stays 400); this one is a status-class defect whose body is already correct, in a different component (the tag-plane refusal's status mapping, not the shared deserializer/validator).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (29 steps: 9 passed, 19 mismatched, 1 blocked, score 31.0%), macie2:

Cause 1 — UntagResource, macie2-tagging-never-created-custom-data-identifier-not-found#task#3:
  divergence_key: service=macie2|UntagResource|status=404->400|keys=status
  verdict: mismatch; expected_status 404, actual_status 400
  detail: "status: expected 404, got 400"
  No body member and no header is reported as diverging, so the emulator's error code and error message already match the recording byte for byte — the status alone is wrong.

Model evidence (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json): service com.amazonaws.macie2#Macie2, version 2020-01-01, protocol restJson1; UntagResource http { method DELETE, uri /tags/{resourceArn}, code 204 }, errors []; ResourceNotFoundException errorKind client, httpError 404, member `message`; ValidationException errorKind client, httpError 400.

Code evidence:
  services/service-com-amazonaws-macie2-macie2/src/ops/untag_resource.rs:226-228 — `let Some(tags) = state.resource_tags_mut(&region, &input.resource_arn) else { return Err(crate::scaffolded::Scaffolded::tagged_resource_not_found()); };`
  services/service-com-amazonaws-macie2-macie2/src/ops/untag_resource.rs:81-87 — the module doc states this refusal as "`NotFoundException` (HTTP 400)", i.e. the wrong status is the documented intent.
  services/service-com-amazonaws-macie2-macie2/src/scaffolded.rs:243-245 — `tagged_resource_not_found()` returns `Scaffolded::Tagging(service_common::tagging_refusal::TaggingRefusal::not_found())`.
  services/service-com-amazonaws-macie2-macie2/src/scaffolded.rs:312-319 — `http_status()` for the `Tagging` variant delegates to the shared refusal's own status.
  services/service-com-amazonaws-macie2-macie2/src/ops/untag_resource.rs:828-836 and :947-955 — in-crate tests assert `status, 400` with error code `NotFoundException` for the not-found rows.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: without ever creating the resource, call UntagResource on a syntactically valid macie2 custom-data-identifier ARN that names no existing resource — HTTP DELETE /tags/<url-encoded resourceArn>?tagKeys=<key> against the macie2 endpoint for the signed region.
3. Observe HTTP 400 with the tag-plane not-found error code and message.
4. Expected (per the recording): HTTP 404 with that same error code and message. Fixture macie2-tagging-never-created-custom-data-identifier-not-found, step task#3.
5. The same refusal is reachable from the other macie2 tag-plane operations (TagResource POST /tags/{resourceArn}, ListTagsForResource GET /tags/{resourceArn}) with an unresolvable ARN, and from any region in which the resource does not exist; each returns 400 today.
