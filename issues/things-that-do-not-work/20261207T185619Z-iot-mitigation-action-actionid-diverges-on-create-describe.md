Issue-Source: trace-sweep-divergence
Issue-Trace: iot-mitigation-action-crud-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-mitigation-action-crud-lifecycle iot-mitigation-action-device-certificate-lifecycle iot-mitigation-action-device-certificate-type iot-mitigation-action-duplicate-create-error iot-mitigation-action-enable-logging-type iot-mitigation-action-lifecycle-and-errors iot-mitigation-action-lifecycle-thing-group iot-mitigation-action-thing-group-lifecycle iot-mitigation-action-thing-group-quarantine-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|DescribeMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|UpdateMitigationAction|2xx->2xx|$.actionId
Issue-Commit: f5d678b91573245741ed58b1b112e7ad46d558c0

# iot mitigation-action actionId diverges on create, describe and update readback

> _Note: this issue was identified against the code base at commit `f5d678b91573245741ed58b1b112e7ad46d558c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMitigationAction

## Description
The identity AWS IoT mints for a Device Defender mitigation action — `actionId` — does not satisfy the recorded corpus on ANY of the three operations that report it. 3 causes, all in the mitigation-action family of the `iot` service, all status 200 -> 200 with `$.actionId` as the only diverging key. NOTE for the fixer: `actionId` is a per-run minted id, so the literal value in a recording is NOT the requirement — do not hardcode a recorded UUID. What is required is the property the recorded id carries (its form, its uniqueness per action, and its stability across create -> describe -> update of one action); the create step asserts the id by SHAPE, not by value.

Cause 1 of 3: CreateMitigationAction reports an `actionId` the recorded create does not admit.
  AWS: Smithy: CreateMitigationAction output members {actionArn: MitigationActionArn, actionId: MitigationActionId}; MitigationActionId is a plain string shape with no @length and no @pattern; CreateMitigationAction$actionId is documented "A unique identifier for the new mitigation action"; http POST /mitigationactions/actions/{actionName}, success 200. The recorded response carries an actionId that the corpus asserts by shape rather than by value (the replay prints expected '<shaped-not-asserted>'), i.e. AWS mints exactly one id for the new action and that id is the one every later reader of the action reports.
  Emulator: the replay reports `$.actionId: value_mismatch (expected '<shaped-not-asserted>', got '5c02018c-60ec-4509-ae33-88ec548652a2')` with expected and actual status both 200 — so the id the emulator mints does not satisfy the recorded create's id assertion. The id comes from `ComAmazonawsIotAwsiotserviceState::mint_mitigation_action_id`, a fresh random version-4 UUID whose only check is that no other record in `mitigation_actions` already holds it.
  Why: a client that persists the `actionId` handed back by the create (and then correlates audit-mitigation-action task results by it) is handed an identity that is not the one AWS's create establishes, so every downstream correlation keyed on that id is built on a value the service contract does not back.
  Fix: the CreateMitigationAction handler's identity minting and the mitigation-action record it writes (the id mint in the mitigation-action state module, not the serializer — the serializer already reports the stored field).
  Traces: iot-mitigation-action-crud-lifecycle#task#2 (representative); the same cluster covers 10 steps across 10 fixtures (iot-mitigation-action-device-certificate-lifecycle#task#2 and #task#4, iot-mitigation-action-device-certificate-type#task#1, iot-mitigation-action-duplicate-create-error#setup#1, iot-mitigation-action-enable-logging-type#task#1, iot-mitigation-action-lifecycle-and-errors#setup#3, iot-mitigation-action-lifecycle-thing-group#task#3, iot-mitigation-action-thing-group-lifecycle#task#2, iot-mitigation-action-thing-group-quarantine-lifecycle#task#3). Code: services/service-com-amazonaws-iot-awsiotservice/src/state/mitigation_actions.rs:386-397 (mint_mitigation_action_id), src/ops/create_mitigation_action.rs:264-291.

Cause 2 of 3: DescribeMitigationAction's readback of the same `actionId` diverges.
  AWS: Smithy: DescribeMitigationAction output carries actionName/actionType/actionArn/actionId/roleArn/actionParams/creationDate/lastModifiedDate; actionId is documented "A unique identifier for this action" — the describe reports the id the create minted for that action, unchanged, for the life of the record.
  Emulator: the replay reports `$.actionId: value_mismatch (expected '5c02018c-60ec-4509-ae33-88ec548652a2', got '5c02018c-60ec-4509-ae33-88ec548652a2')`, status 200 -> 200. The two rendered strings are textually identical, so this cluster is almost certainly collateral of Cause 1: the create step failed its id assertion, so the id binding the corpus establishes from the create is never satisfied and the readback assertion fails with it. It is reported as its own cluster, so it must be re-replayed in its own right rather than assumed closed.
  Why: a client that creates an action and then reads it back must see one id; if the id channel the corpus asserts is not satisfied, a client cannot rely on create and describe agreeing about the action's identity.
  Fix: same component as Cause 1 — nothing in the describe path copies or re-mints the id (it clones the stored record), so the describe is expected to come good once the minted identity does. Re-replay to confirm.
  Traces: iot-mitigation-action-crud-lifecycle#task#3 (representative); the cluster covers 10 steps across 10 fixtures (also iot-mitigation-action-crud-lifecycle#task#5, iot-mitigation-action-device-certificate-lifecycle#task#3, iot-mitigation-action-device-certificate-type#task#2, iot-mitigation-action-duplicate-create-error#task#3, iot-mitigation-action-enable-logging-type#task#2, iot-mitigation-action-lifecycle-and-errors#task#4, iot-mitigation-action-lifecycle-thing-group#task#4, iot-mitigation-action-thing-group-lifecycle#task#3, iot-mitigation-action-thing-group-quarantine-lifecycle#task#4). Code: src/ops/describe_mitigation_action.rs:163-176, src/state/mitigation_actions.rs:348-359 (to_description).

Cause 3 of 3: UpdateMitigationAction's `actionId` diverges the same way.
  AWS: Smithy: UpdateMitigationAction output {actionArn: MitigationActionArn, actionId: MitigationActionId}; http PATCH /mitigationactions/actions/{actionName}, success 200. The update changes the role and the parameters, never the identity: it reports back the id the action already has.
  Emulator: the replay reports `$.actionId: value_mismatch (expected '5c02018c-60ec-4509-ae33-88ec548652a2', got '5c02018c-60ec-4509-ae33-88ec548652a2')`, status 200 -> 200 — the same textually-identical rendering as Cause 2, i.e. the id channel the corpus asserts is unsatisfied on the update leg too.
  Why: a client that updates an action and keys its records on the returned id cannot rely on it being the action's established identity.
  Fix: same component as Cause 1; the update path deliberately leaves name, id and ARN untouched (apply_update), so this leg should come good with the mint. Re-replay to confirm.
  Traces: iot-mitigation-action-crud-lifecycle#task#4 (the cluster's only member). Code: src/state/mitigation_actions.rs:331-344 (apply_update).

No open issue owns any of these three replay keys (the only mitigation-action-adjacent open issues are about unrelated IoT planes), so all three are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 1177 steps, 1106 passed, score 94.0%). The three divergence clusters, verbatim:

1) service=iot|CreateMitigationAction|status=200->200|keys=$.actionId — fixture_id iot-mitigation-action-crud-lifecycle, step_key task#2, verdict mismatch, expected_status 200, actual_status 200, affected_count 10, detail: "$.actionId: value_mismatch (expected '<shaped-not-asserted>', got '5c02018c-60ec-4509-ae33-88ec548652a2')"

2) service=iot|DescribeMitigationAction|status=200->200|keys=$.actionId — fixture_id iot-mitigation-action-crud-lifecycle, step_key task#3, verdict mismatch, expected_status 200, actual_status 200, affected_count 10, detail: "$.actionId: value_mismatch (expected '5c02018c-60ec-4509-ae33-88ec548652a2', got '5c02018c-60ec-4509-ae33-88ec548652a2')"

3) service=iot|UpdateMitigationAction|status=200->200|keys=$.actionId — fixture_id iot-mitigation-action-crud-lifecycle, step_key task#4, verdict mismatch, expected_status 200, actual_status 200, affected_count 1, detail: "$.actionId: value_mismatch (expected '5c02018c-60ec-4509-ae33-88ec548652a2', got '5c02018c-60ec-4509-ae33-88ec548652a2')"

None of the three carries a stub_path, and none carries an owned_by, so none is already filed. 21 recorded steps in total diverge on $.actionId.

Model evidence (smithy_query on services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): CreateMitigationAction output {actionArn, actionId}; UpdateMitigationAction output {actionArn, actionId}; DescribeMitigationAction output includes actionId; shape MitigationActionId = plain string (no length, no pattern).

Emulator code: state/mitigation_actions.rs:386 `pub fn mint_mitigation_action_id(&self) -> String { loop { let candidate = super::fresh_uuid(); ... } }` and state.rs:1569 `fresh_uuid()` = random v4 UUID.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Re-replay fixture iot-mitigation-action-crud-lifecycle and watch steps task#2 (CreateMitigationAction), task#3 and task#5 (DescribeMitigationAction) and task#4 (UpdateMitigationAction): each reports a $.actionId mismatch at HTTP 200.
4. Equivalently by hand: POST /mitigationactions/actions/<name> with a roleArn and a single-member actionParams, then GET and PATCH the same path, and compare the actionId each response reports against the recorded assertions.
5. The other 9 mitigation-action fixtures listed under Traces reproduce the same two clusters.
