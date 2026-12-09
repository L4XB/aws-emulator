Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-automated-reasoning-import-build-assets-and-annotations
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-reasoning-policy-refine-annotations bedrock-automated-reasoning-policy-import-build-and-test-run bedrock-automated-reasoning-scenarios-and-test-results bedrock-automated-reasoning-policy-update-validation
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyAnnotations|2xx->2xx|$.annotationSetHash
Issue-Key: bedrock|GetAutomatedReasoningPolicyAnnotations|2xx->2xx|$.annotations[*]
Issue-Key: bedrock|GetAutomatedReasoningPolicyAnnotations|2xx->2xx|$.updatedAt
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.aggregatedTestFindingsResult
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.testFindings
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.testRunResult
Issue-Key: bedrock|GetAutomatedReasoningPolicy|2xx->2xx|$.definitionHash
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# bedrock automated-reasoning build state diverges: annotation sets, their hashes, definitionHash and test findings are not derived from the policy

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyAnnotations

## Description
Six net-new causes. The bedrock Automated Reasoning surface answers 200 for every one of these reads, but the content it serves is not a function of the policy and build-workflow state the preceding steps created: annotation sets are stale or invented, their hash is a constant, the policy definition hash does not match AWS's digest of the same definition, and a completed test run carries no result.

Cause 1 of 6 - annotationSetHash is not a digest of the annotation set.
AWS: Smithy GetAutomatedReasoningPolicyAnnotations output annotationSetHash -> AutomatedReasoningPolicyHash, @required, @length min 128 max 128, @pattern ^[0-9a-z]{128}$ — a 128-character lowercase-hex SHA-512. Recorded behavior: for a build workflow whose annotation set is empty the value is the SHA-512 of empty input (cf83e135...27da3e), and for a non-empty set it is a different digest (dd27eb6f...dfd5e0): the hash tracks the annotation set's canonical content.
Emulator: serves a 128-hex value that is the same for two different annotation sets of the same policy (b25b294c...c15d6af at both task#10 and task#12, and c2ae5dd9...eedfe0 at both refine steps), so it is a per-workflow constant, not a digest of the set. For the empty set it is not SHA-512("").
Why: the hash is the client's change-detection and optimistic-concurrency handle for annotations. A client that re-reads to see whether its edits landed, or that passes the hash back to guard an update, sees "unchanged" after a change and cannot detect drift at all.
Fix: the annotation-set state/serializer in the bedrock control-plane crate — compute annotationSetHash as SHA-512 over the canonical serialization of the stored annotation list. Hypothesis: AWS canonicalizes the annotation list exactly as returned, since the empty set hashes to SHA-512 of zero bytes.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#10.

Cause 2 of 6 - annotations from an imported/built workflow are not returned.
AWS: GetAutomatedReasoningPolicyAnnotations output annotations -> AutomatedReasoningPolicyAnnotationList, @required, @length 0..10; after a document-import build workflow AWS returns the annotation entries the build produced (recorded: [{"addVariable": {"name": "needsCatering", "type": "BOOL", "description": "Whether the meeting orders catering."}}]).
Emulator: 200 with annotations absent/empty at that step, plus the constant hash of cause 1.
Why: a client driving the import -> review -> refine loop sees no proposed annotations and cannot review or amend the build's output, so the whole workflow stalls at a successful-looking empty read.
Fix: the build-workflow state in the bedrock control-plane crate — persist the annotations a build/import workflow produces and return them from the annotations read.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#12.

Cause 3 of 6 - the annotations read returns entries the workflow does not have.
AWS: recorded behavior — at this point of the refine fixture the workflow's annotation set is empty, so annotations is an empty list.
Emulator: returns two entries ({"addVariable": {"name": "breakfastIncluded", ...}} and {"addRule": {"expression": "(=> (>= nightsBooked 7) breakfastIncluded)"}}) that belong to a different point in the fixture's lifecycle, i.e. the read is answered from state not scoped to the requested policyArn+buildWorkflowId.
Why: a client reviewing a fresh workflow is shown annotations it never proposed and may accept or build on them.
Fix: scope the annotation-set read to the (policyArn, buildWorkflowId) pair in the annotations handler/state.
Traces: bedrock-reasoning-policy-refine-annotations#task#4.

Cause 4 of 6 - annotation updates are not persisted; the read-back is the pre-update set with a fresh timestamp.
AWS: after an update that deletes a rule and adds a variable, the annotations read returns the new set ([{"deleteRule": {"ruleId": ...}}, {"addVariable": {"name": "lateCheckout", "type": "BOOL", ...}}]), a hash that changed with it, and an updatedAt equal to the update's own timestamp (the fixture asserts updatedAt against the value the update call returned).
Emulator: returns the pre-update entries, the unchanged constant hash, and a newly minted updatedAt generated at read time.
Why: the client's edit silently does not take effect while the call reports success, and updatedAt cannot be used to order or correlate changes because it is regenerated per read.
Fix: the annotations update handler must write through to the workflow's annotation state, and the read must return the stored updatedAt rather than the current clock.
Traces: bedrock-reasoning-policy-refine-annotations#task#7.

Cause 5 of 6 - GetAutomatedReasoningPolicyTestResult returns a testResult with no outcome.
AWS: Smithy GetAutomatedReasoningPolicyTestResult output testResult -> AutomatedReasoningPolicyTestResult, @required. Recorded behavior: it carries testRunResult ("PASSED"), aggregatedTestFindingsResult ("VALID") and testFindings — a list whose valid finding names the supportingRules that justified it (each with a rule id and the policy version ARN).
Emulator: 200 with testResult present but testRunResult, aggregatedTestFindingsResult and testFindings all absent — the policy test never actually evaluates the test case.
Why: a caller polling for a test outcome never gets one; pass/fail gates on an Automated Reasoning policy cannot be built on the emulator because the result that decides them is missing.
Fix: the test-run execution/state behind GetAutomatedReasoningPolicyTestResult — evaluate the test case against the built policy and populate the run result, aggregated findings result and per-finding supporting rules.
Traces: bedrock-automated-reasoning-policy-import-build-and-test-run#task#6 (cluster also covers bedrock-automated-reasoning-scenarios-and-test-results#task#13).

Cause 6 of 6 - definitionHash does not match AWS's digest of the same policy definition.
AWS: Smithy GetAutomatedReasoningPolicy/UpdateAutomatedReasoningPolicy definitionHash -> AutomatedReasoningPolicyHash (@length 128, @pattern ^[0-9a-z]{128}$) — a deterministic SHA-512 over the policy definition, so the same definition always hashes to the same value (recorded f16ba1ce...8c87af after the fixture's update).
Emulator: returns a well-shaped but different 128-hex value (9b9c3b30...aec16ff) for that same definition, so the hash is not reproducible against AWS for identical content.
Why: definitionHash is how a client detects that a policy definition changed (and compares a local copy against the service); a digest computed over different bytes makes those comparisons report spurious drift.
Fix: the policy-definition hashing in the bedrock control-plane crate's policy state. Hypothesis: AWS hashes a canonical JSON serialization of the policyDefinition (sorted members, no insignificant whitespace); the emulator appears to hash its own internal representation.
Traces: bedrock-automated-reasoning-policy-update-validation#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; all six steps answered 200 where 200 was expected, with body divergences:

Cause 1 - bedrock-automated-reasoning-import-build-assets-and-annotations#task#10 (GetAutomatedReasoningPolicyAnnotations):
  expected $.annotationSetHash = cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e (SHA-512 of empty input)
  actual   $.annotationSetHash = b25b294cb4deb69ea00a4c3cf3113904801b6015e5956bd019a8570b1fe1d6040e944ef3cdee16d0a46503ca6e659a25f21cf9ceddc13f352a3c98138c15d6af

Cause 2 - same fixture, task#12 (cluster also covers task#14):
  expected $.annotationSetHash = dd27eb6fd7971deab3a7090e3b85bd729b9bd4aa50efd7d4608c2f684a86f25f232fcb243fd0b814b9b08089fde72015b7cb600210bebe98b925084508dfd5e0
  actual   b25b294c...c15d6af — the SAME value the emulator served at task#10 for a different annotation set
  expected $.annotations[0] = {"addVariable": {"description": "Whether the meeting orders catering.", "name": "needsCatering", "type": "BOOL"}}; actual: absent

Cause 3 - bedrock-reasoning-policy-refine-annotations#task#4:
  expected $.annotations = [] ; actual $.annotations[0] = {"addVariable": {"name": "breakfastIncluded", "type": "BOOL", "description": "Whether the booking includes breakfast."}}, $.annotations[1] = {"addRule": {"expression": "(=> (>= nightsBooked 7) breakfastIncluded)"}} (reported as extra)
  expected $.annotationSetHash = cf83e135...27da3e ; actual c2ae5dd9...eedfe0

Cause 4 - bedrock-reasoning-policy-refine-annotations#task#7:
  expected $.annotations[0] = {"deleteRule": {"ruleId": "STAY00000001"}}, $.annotations[1] = {"addVariable": {"description": "Whether the guest asked for a late checkout.", "name": "lateCheckout", "type": "BOOL"}}
  actual   the task#4 entries (breakfastIncluded / addRule) unchanged
  expected $.annotationSetHash = a029272e...99e273 ; actual c2ae5dd9...eedfe0 (unchanged from task#4)
  expected $.updatedAt = the timestamp the preceding update returned ; actual a read-time value

Cause 5 - bedrock-automated-reasoning-policy-import-build-and-test-run#task#6 (GetAutomatedReasoningPolicyTestResult; cluster also covers bedrock-automated-reasoning-scenarios-and-test-results#task#13):
  expected $.testResult.testRunResult = "PASSED" ; actual: absent
  expected $.testResult.aggregatedTestFindingsResult = "VALID" ; actual: absent
  expected $.testResult.testFindings = [{"valid": {"supportingRules": [{"id": "RSHIP0000001", "policyVersionArn": "arn:aws:bedrock:...:automated-reasoning-policy/<id>:<uuid>"}]}}] ; actual: absent

Cause 6 - bedrock-automated-reasoning-policy-update-validation#task#4 (GetAutomatedReasoningPolicy):
  expected $.definitionHash = f16ba1ceca36e1d21adce559481add6a4998b79ae203d933fd0206a28d5c2896513dd62f57b293cba282441269a72063b1d9da02fcf2b421e9bf8495ff8c87af
  actual   9b9c3b30f95cf1f6ea0e00cd36034bf34ac71f9b5cb1cd07596c965d63461eb9e4c91370214b0495663fa8675fb0bbda6d965c6fe4a8a7b61eeaec836aec16ff

Model citations: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice — GetAutomatedReasoningPolicyAnnotations output {policyArn, name, buildWorkflowId, annotations (@required, 0..10), annotationSetHash (@required, @length 128, ^[0-9a-z]{128}$), updatedAt (@required, @timestampFormat date-time)}; GetAutomatedReasoningPolicyTestResult output testResult @required; UpdateAutomatedReasoningPolicy output definitionHash @required with the same hash shape. (The recorded values above are examples of the rule, not requirements in themselves; the requirement is that the hash is a digest of the returned content and that the content is the stored workflow state.)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; replay simparity-wire-aws-v1.
2. Causes 1-2: run fixture bedrock-automated-reasoning-import-build-assets-and-annotations to its annotation reads (steps task#10, task#12) — GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/annotations. Check that annotationSetHash is SHA-512 of the canonical annotation set (SHA-512 of empty input when the set is empty) and differs between the two reads, and that the build's addVariable entry is returned.
3. Causes 3-4: run fixture bedrock-reasoning-policy-refine-annotations; read annotations before any update (task#4) and after the delete-rule/add-variable update (task#7). The first read must be empty; the second must show the updated set, a changed hash and the updatedAt the update returned.
4. Cause 5: run fixture bedrock-automated-reasoning-policy-import-build-and-test-run to task#6 — GET .../test-cases/{testCaseId}/test-results and assert testRunResult, aggregatedTestFindingsResult and testFindings are populated.
5. Cause 6: run fixture bedrock-automated-reasoning-policy-update-validation to task#4 — PATCH the policy definition then GET the policy and compare definitionHash with the digest AWS returns for the same definition.
