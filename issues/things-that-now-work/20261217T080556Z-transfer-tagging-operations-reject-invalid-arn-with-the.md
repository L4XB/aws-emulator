Issue-Source: trace-sweep-divergence
Issue-Trace: list-tags-for-resource-arn-pattern-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-tags-for-resource-arn-pattern-edge tag-resource-arn-pattern-edge untag-resource-arn-pattern-edge list-tags-for-resource-arn-length-and-max-results-edges
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: transfer|TagResource|4xx->4xx|$.Message
Issue-Key: transfer|UntagResource|4xx->4xx|$.Message
Issue-Key: transfer|ListTagsForResource|4xx->2xx|$.Message
Issue-Key: transfer|ListTagsForResource|4xx->2xx|$.__type
Issue-Key: transfer|ListTagsForResource|4xx->2xx|status
Issue-Key: transfer|ListTagsForResource|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# Transfer tagging operations reject invalid Arn with the wrong error code and a non-AWS message

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
The three tagging operations share one Arn validator, and that validator is wrong in three ways: its message is emulator-authored rather than AWS's, it is skipped entirely above a certain Arn length, and in another length band it raises the wrong error code. 5 causes, one shared component.

Smithy: ListTagsForResource/TagResource/UntagResource input member Arn -> shape Arn, @required, @length min 20 max 1600, @pattern ^arn:\\S+$. All three bind InvalidRequestException (client, httpError 400); none of them binds ValidationException.

Message rule for this error class: AWS answers HTTP 400 with __type 'InvalidRequestException' and Message 'Invalid ARN: <arn>'. The fixed text is 'Invalid ARN: '; the variable part is the request's own Arn value, echoed verbatim. The emulator's 'Invalid Arn ARN' is not AWS's wording at all — it names the member and a literal, and never echoes the value.

Cause 1 of 5: ListTagsForResource with an Arn that fails ^arn:\\S+$.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid ARN: ' + the request's Arn (recorded example: 'Invalid ARN: transfer:server/s-0123456789abcdef0').
  Emulator: HTTP 400 and InvalidRequestException, but Message 'Invalid Arn ARN' — fixed emulator text with no echo of the offending value.
  Why: a client that parses the message to report which ARN it got wrong, or matches on AWS's wording, cannot identify the bad input; in a multi-ARN batch it cannot tell which ARN failed.
  Fix: the shared Arn validation for the tagging operations — the message template.
  Traces: list-tags-for-resource-arn-pattern-edge#task#1 (cluster also covers #task#2).

Cause 2 of 5: TagResource with an Arn that fails the same pattern.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid ARN: ' + the request's Arn (recorded example: 'Invalid ARN: urn:aws:transfer::profile/p-0123456789abcdef0').
  Emulator: same 'Invalid Arn ARN'.
  Why/Fix: as cause 1.
  Traces: tag-resource-arn-pattern-edge#task#2 (cluster also covers #task#3).

Cause 3 of 5: UntagResource with an Arn that fails the same pattern.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid ARN: ' + the request's Arn (recorded example: 'Invalid ARN: ARN:aws:transfer::profile/p-0123456789abcdef0' — note the scheme is case-sensitive, so an upper-case 'ARN:' prefix is a pattern failure).
  Emulator: same 'Invalid Arn ARN'.
  Why/Fix: as cause 1.
  Traces: untag-resource-arn-pattern-edge#task#2 (cluster also covers #task#3).

Cause 4 of 5: ListTagsForResource accepts an over-length invalid Arn instead of rejecting it.
  AWS: Arn has @length max 1600; an Arn past that bound is rejected with HTTP 400, __type 'InvalidRequestException' and Message 'Invalid ARN: ' + the request's Arn.
  Emulator: HTTP 200 with no error body at all — the validator does not run on this input, so the call succeeds.
  Why: the client gets a successful empty tag listing for a resource reference that is not a valid ARN, and treats 'no tags' as fact instead of handling an input error. This is the most damaging cause in the bundle: a rejection becomes a success.
  Fix: the same shared Arn validation — the length bound must be enforced before the lookup, not bypassed.
  Traces: list-tags-for-resource-arn-length-and-max-results-edges#task#5.

Cause 5 of 5: ListTagsForResource raises ValidationException instead of InvalidRequestException for an over-length Arn in the adjacent length band.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid ARN: ' + the request's Arn. ListTagsForResource does not model ValidationException at all.
  Emulator: HTTP 400 with __type 'ValidationException' and no Message member.
  Why: the client's error handling dispatches on __type; an unmodelled code falls through to a generic/unknown-error branch and is retried or surfaced as an SDK fault rather than an input error, and the absent Message leaves nothing to report.
  Fix: the same shared Arn validation — the error type it raises and the message it attaches.
  Traces: list-tags-for-resource-arn-length-and-max-results-edges#task#6.

## Evidence
Cause 1 (representative): $.Message expected 'Invalid ARN: transfer:server/s-0123456789abcdef0', got 'Invalid Arn ARN' (status 400 both sides). Cause 2: expected 'Invalid ARN: urn:aws:transfer::profile/p-0123456789abcdef0', got 'Invalid Arn ARN'. Cause 3: expected 'Invalid ARN: ARN:aws:transfer::profile/p-0123456789abcdef0', got 'Invalid Arn ARN'. Cause 4: status expected 400, got 200; $.__type expected 'InvalidRequestException', got None; $.Message expected 'Invalid ARN: <over-length arn>', got None. Cause 5: status 400 both sides, $.__type expected 'InvalidRequestException', got 'ValidationException'; $.Message expected 'Invalid ARN: <over-length arn>', got None.

## Steps to Reproduce
Replay fixtures list-tags-for-resource-arn-pattern-edge (task#1), tag-resource-arn-pattern-edge (task#2), untag-resource-arn-pattern-edge (task#2) and list-tags-for-resource-arn-length-and-max-results-edges (task#5, task#6). Each sends an Arn that violates ^arn:\\S+$ or the @length max 1600 bound and compares the HTTP status, $.__type and $.Message against the recorded response.
