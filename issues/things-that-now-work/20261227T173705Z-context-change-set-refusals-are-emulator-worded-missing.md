Issue-Source: trace-sweep-divergence
Issue-Trace: context-change-set-missing-and-invalid-requests
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-change-set-missing-and-invalid-requests
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|CreateChangeSet|4xx->4xx|$.message
Issue-Key: context|ListChangeSets|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# context change-set refusals are emulator-worded: missing agent context and empty operations list

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Three independent net-new causes in the com.amazonaws.context emulator, all found by replaying the wire fixture corpus simparity-wire-aws-v1. In every one the HTTP status and the error code are already correct and only the error MESSAGE diverges, so the refusal decision is right and the wording is wrong. None of them is covered by an open issue; the nearest filed context work is 20261223T124917Z-context-2-net-new-causes-createconnection-s-clienttoken.md (open), whose Cause 1 is the same habit — an emulator-authored refusal sentence that splices a caller/state value into the text — but on CreateConnection's clientToken-reuse path, a different message produced by a different handler, and 20261227T131502Z-context-a-glue-data-catalog-connection-never-ingests.md (open), which is about change sets never being published, not about refusal wording. Both CreateChangeSet and ListChangeSets were previously unimplemented scaffold stubs; they now answer, and these are the first fidelity findings against them.

Cause 1 of 3: CreateChangeSet's refusal for an agent context that does not exist is re-worded and echoes the resolved agent-context ARN.
AWS: Smithy (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): CreateChangeSet.agentContextId -> AgentContextIdentifier, required, @length 1..180, @pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\-]{1,32}:\d{12}:agent-context/)?[a-z0-9]+(-[a-z0-9]+)*$; modeled error ResourceNotFoundException, errorKind client, httpError 404, shape doc "The specified resource was not found. Check that the ID is correct and that the resource exists in your account and Region." The recorded response gives this message class as the fixed sentence "The specified agent context does not exist." — it has NO variable part at all: neither the agent-context id, nor its ARN, nor the account or Region appear in it. (The identifying value, when AWS reports one for this class, belongs in ResourceNotFoundException's separate resourceId/resourceType members, not inside message.)
Emulator: 404 with the ResourceNotFoundException code (status and code both correct) but the message "Agent context not found: <resolved agent-context ARN>" — a re-worded sentence that additionally interpolates the ARN the emulator built from the request. Recorded instance: "Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-b8c909775db16a941d500692c3b0315e"; that ARN's Region, account number and ac- id are per-run values filling the emulator's template and are not part of any requirement — the defect is the template, not those values.
Why: a client that matches, logs or surfaces AWS's refusal sentence for a missing agent context (error-message assertions, support runbooks, UI strings keyed off the sentence) sees text AWS never sends, and a caller-supplied identifier is leaked into the error body where AWS states the rule without echoing anything.
Fix: the CreateChangeSet handler's agent-context lookup branch and the ResourceNotFoundException it constructs (the context service's change-set operation handler / its error construction) — emit AWS's fixed sentence and stop interpolating the resolved ARN.
Traces: context-change-set-missing-and-invalid-requests#task#1.

Cause 2 of 3: ListChangeSets' refusal for an agent context that does not exist carries the same wrong sentence, so the defect is in the shared not-found path rather than in one operation.
AWS: Smithy: ListChangeSets.agentContextId -> AgentContextIdentifier, required, same constraints; modeled error ResourceNotFoundException, errorKind client, httpError 404. The recorded response gives the same fixed, variable-free message as Cause 1: "The specified agent context does not exist."
Emulator: 404 with the ResourceNotFoundException code and the message "Agent context not found: <resolved agent-context ARN>" (recorded instance: "Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-b8c909775db16a941d500692c3b0315e" — again a per-run ARN filling the template).
Why: same client impact as Cause 1, and because a read-only operation and a write operation produce the identical wrong text, every operation that resolves an agent context by id is expected to diverge the same way until the shared helper is corrected — fixing only CreateChangeSet leaves this one wrong.
Fix: the agent-context resolution helper shared by the change-set operations (and whatever ResourceNotFoundException factory it calls) in the context service's state/lookup layer, so one correction covers every operation that looks an agent context up.
Traces: context-change-set-missing-and-invalid-requests#task#3.

Cause 3 of 3: CreateChangeSet's refusal of an empty operations list is re-worded and names the operation in the message.
AWS: Smithy: CreateChangeSet.operations -> ChangeSetOperationList, required, @length min 0 max 1000 (so the empty list is NOT rejected by the modeled length constraint — this is a service-side rule, recorded behavior only); modeled error ValidationException, errorKind client, httpError 400, whose `reason` member is required (fieldValidationFailed for a field-level failure). The recorded response gives the message "operations must hold at least one operation." — fixed text whose only variable part is the member name `operations` taken from the request shape; the API operation name is NOT part of it.
Emulator: 400 with the ValidationException code (status and code correct) and the message "operations must contain at least 1 entry on CreateChangeSet." — a re-worded constraint sentence ("must contain at least 1 entry" instead of "must hold at least one operation") that additionally appends the API operation name.
Why: a client asserting on, or parsing, AWS's wording for a rejected empty operations list gets a different sentence; and because the emulator's text is a generic minimum-entries template, the specific collection the rule is about ("at least one operation") is lost, so the message no longer tells the caller what to send.
Fix: the CreateChangeSet input-validation path that enforces the non-empty operations rule (and the generic minimum-entries message template it borrows) — emit AWS's sentence for this rule, keep the member name as its only interpolation, and drop the trailing operation name.
Traces: context-change-set-missing-and-invalid-requests#task#5.

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against the emulator built from this checkout: 9 fixtures replayed, 68 steps, 47 passed, score 69.1%, bootstrap_signal false, emulator_up true (/__admin/health answered 200). 3 divergence clusters were reported that are not already filed; the remaining mismatches are blocked by unimplemented scaffold stubs and were skipped.

Cause 1 — fixture context-change-set-missing-and-invalid-requests, step task#1, operation CreateChangeSet, verdict mismatch, expected_status 404 / actual_status 404 (status and error code agree):
  $.message: value_mismatch
    expected: 'The specified agent context does not exist.'
    actual:   'Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-b8c909775db16a941d500692c3b0315e'
  divergence_key: service=context|CreateChangeSet|status=404->404|keys=$.message

Cause 2 — fixture context-change-set-missing-and-invalid-requests, step task#3, operation ListChangeSets, verdict mismatch, expected_status 404 / actual_status 404:
  $.message: value_mismatch
    expected: 'The specified agent context does not exist.'
    actual:   'Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-b8c909775db16a941d500692c3b0315e'
  divergence_key: service=context|ListChangeSets|status=404->404|keys=$.message
  (Same wrong sentence from a different operation — evidence that the not-found message is produced by a shared path.)

Cause 3 — fixture context-change-set-missing-and-invalid-requests, step task#5, operation CreateChangeSet, verdict mismatch, expected_status 400 / actual_status 400:
  $.message: value_mismatch
    expected: 'operations must hold at least one operation.'
    actual:   'operations must contain at least 1 entry on CreateChangeSet.'
  divergence_key: service=context|CreateChangeSet|status=400->400|keys=$.message

Model evidence (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): CreateChangeSet binds ResourceNotFoundException (404) and ValidationException (400) among its errors and ListChangeSets binds ResourceNotFoundException (404); ResourceNotFoundException has required `message` plus optional `resourceId`/`resourceType` (ResourceType includes `agent-context`); ValidationException has required `message` and required `reason`; ChangeSetOperationList is @length min 0 max 1000, so the empty-operations refusal is a service rule the model does not state — recorded behavior only.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the wire fixture corpus simparity-wire-aws-v1 (replay_wire_corpus); fixture context-change-set-missing-and-invalid-requests exercises all three causes.
3. Cause 1 (step task#1): call CreateChangeSet with an agentContextId naming an agent context that does not exist in the account/Region (e.g. a well-formed 'ac-<hex>' id that was never created) and a non-empty operations list. The call is correctly refused 404 ResourceNotFoundException, but the message reads 'Agent context not found: arn:aws:context:<region>:<account>:agent-context/<id>' instead of AWS's 'The specified agent context does not exist.'
4. Cause 2 (step task#3): call ListChangeSets with that same non-existent agentContextId (and the required status filter). Refused 404 ResourceNotFoundException with the identical wrong sentence 'Agent context not found: <resolved ARN>' instead of 'The specified agent context does not exist.'
5. Cause 3 (step task#5): call CreateChangeSet against an agent context that DOES exist with operations=[] (the empty list). The call is correctly refused 400 ValidationException, but the message reads 'operations must contain at least 1 entry on CreateChangeSet.' instead of AWS's 'operations must hold at least one operation.'
6. Re-replay fixture context-change-set-missing-and-invalid-requests steps task#1, task#3 and task#5 to confirm all three messages; each must match character-for-character, with no agent-context id/ARN, account, Region or API operation name interpolated.
