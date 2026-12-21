Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-deregister-patch-group-baseline-id-charset-edge
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-deregister-patch-group-baseline-id-charset-edge
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DeregisterPatchBaselineForPatchGroup|4xx->4xx|$.Message
Issue-Key: ssm|DeregisterPatchBaselineForPatchGroup|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b

# ssm DeregisterPatchBaselineForPatchGroup answers AccessDeniedException with a message where AWS answers InvalidResourceId with none

> _Note: this issue was identified against the code base at commit `a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeregisterPatchBaselineForPatchGroup

## Description
Cause 1 of 1 — DeregisterPatchBaselineForPatchGroup (fixture ssm-deregister-patch-group-baseline-id-charset-edge, step task#5).
AWS: Smithy: DeregisterPatchBaselineForPatchGroup.BaselineId @length(20,128) @pattern ^[a-zA-Z0-9_\-:/]{20,128}$ (required) and PatchGroup @length(1,256) (required); the operation models exactly two errors — InvalidResourceId (HTTP 400) and InternalServerError (HTTP 500). AccessDeniedException is NOT one of them. Recorded behavior: for a BaselineId that satisfies the pattern and length but is at the charset edge and resolves to no baseline, AWS answers HTTP 400 with the error body carrying __type 'InvalidResourceId' and NO Message member at all — this error class is emitted with the type alone, so there is no message text to reproduce.
Emulator: HTTP 400 with __type 'AccessDeniedException' and an added Message 'One or more request parameters are invalid. Invalid ARN.' — a wrong error code plus fixed text AWS does not emit for this error class. The emulator treats an unresolvable but in-pattern baseline id as an ARN/authorization problem instead of an invalid resource id.
Why: a generated SDK client maps __type to a typed exception. It has no modeled AccessDeniedException for this operation, so the refusal surfaces as an unknown/unmodeled service error or, worse, is routed through credential/permission retry logic, while code that catches InvalidResourceId to re-resolve or create the baseline never runs. The spurious Message also makes the refusal look like a request-shape failure rather than a missing resource.
Fix: the DeregisterPatchBaselineForPatchGroup handler's baseline-id resolution — an in-pattern BaselineId that names no baseline must raise the modeled InvalidResourceId (400) with no message member, not an ARN-shaped access-denied refusal.
Traces: ssm-deregister-patch-group-baseline-id-charset-edge#task#5.

No open issue owns this cluster (the replay reports owned_by empty); open issue '20261219T095403Z-ssm-refusals-answer-the-wrong-error-code-and.md' covers the same class on other operations but not this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

fixture ssm-deregister-patch-group-baseline-id-charset-edge step task#5 — DeregisterPatchBaselineForPatchGroup: expected_status 400, actual_status 400, verdict mismatch. detail:
  "$.__type: value_mismatch (expected 'InvalidResourceId', got 'AccessDeniedException')"
  "$.Message: unexpected_present (expected None, got 'One or more request parameters are invalid. Invalid ARN.')"

Expected (AWS): HTTP 400, __type 'InvalidResourceId', no Message member.
Actual (emulator): HTTP 400, __type 'AccessDeniedException', Message 'One or more request parameters are invalid. Invalid ARN.' — the whole string is fixed text the emulator supplies; it interpolates nothing from the request, and AWS supplies no message at all for this error class.

Model: the operation's error set is exactly {InvalidResourceId (400), InternalServerError (500)}; AccessDeniedException is not bound to it.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Observe fixture ssm-deregister-patch-group-baseline-id-charset-edge step task#5 diverge: the recorded AWS response is 400 / __type InvalidResourceId with no Message, the emulator answers 400 / __type AccessDeniedException with Message 'One or more request parameters are invalid. Invalid ARN.'.
4. Equivalently: call DeregisterPatchBaselineForPatchGroup with a BaselineId that matches ^[a-zA-Z0-9_\-:/]{20,128}$ but names no baseline in the Region, plus any valid PatchGroup.
5. Re-replay that fixture step after the fix; the refusal must carry __type InvalidResourceId and no Message member.
