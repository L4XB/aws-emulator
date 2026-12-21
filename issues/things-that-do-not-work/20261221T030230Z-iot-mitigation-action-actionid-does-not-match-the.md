Issue-Source: trace-sweep-divergence
Issue-Trace: iot-mitigation-action-crud-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-mitigation-action-crud-lifecycle iot-mitigation-action-device-certificate-lifecycle iot-mitigation-action-device-certificate-type iot-mitigation-action-duplicate-create-error iot-mitigation-action-enable-logging-type iot-mitigation-action-lifecycle-and-errors iot-mitigation-action-lifecycle-thing-group iot-mitigation-action-name-length-bound iot-mitigation-action-name-pattern-bound iot-mitigation-action-thing-group-lifecycle iot-mitigation-action-thing-group-quarantine-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|DescribeMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|UpdateMitigationAction|2xx->2xx|$.actionId
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 076909bfdacadd83505446ae299614ee6cad67b7

# iot mitigation-action actionId does not match the recorded identity

> _Note: this issue was identified against the code base at commit `076909bfdacadd83505446ae299614ee6cad67b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMitigationAction

## Description
THREE net-new causes, all on the actionId the iot mitigation-action plane reports, found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. The three clusters together cover 23 replayed steps across 12 fixtures and are reported with empty stub_path and empty owned_by; no open issue carries their replay keys. ALL THREE must be closed before this issue is submitted. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

=== Cause 1 of 3: CreateMitigationAction's actionId is not of the shape AWS mints ===
AWS: Smithy CreateMitigationAction (POST /mitigationactions/actions/{actionName}) output members actionArn -> MitigationActionArn and actionId -> MitigationActionId (a plain string, no pattern in the model). Recorded behavior only: actionId is a per-action identifier minted by the service at create time, so the fixture does not assert its literal value - it asserts its SHAPE (the recording's expected is '<shaped-not-asserted>'), and the emulator's value fails that shape assertion on every one of the 12 recorded CreateMitigationAction steps, across 12 distinct fixtures. Hypothesis: the emulator mints the id from a fixed or deterministic source rather than minting a fresh per-action identifier of the recorded form, so the same value is reported for different mitigation actions.
Emulator: 200 with the right body members, but $.actionId carries a value that does not satisfy the recorded identifier shape (the representative step reports 615a2ede-319d-4119-a2bf-4f492e9a1e39; that literal is this run's value, not a requirement).
Why: actionId is the handle a caller stores to correlate an action with the audit-mitigation tasks that run it; an identifier that is not minted per action makes two different mitigation actions indistinguishable by id, and a client validating the identifier's form rejects the response.
Fix: the CreateMitigationAction handler / the mitigation-action state that allocates the action record's id - mint a fresh identifier per action, of the form the recording shows, and store it on the record.
Traces: iot-mitigation-action-crud-lifecycle#task#2 (cluster also covers iot-mitigation-action-device-certificate-lifecycle#task#2 and #task#4, iot-mitigation-action-device-certificate-type#task#1, iot-mitigation-action-duplicate-create-error#setup#1, iot-mitigation-action-enable-logging-type#task#1, iot-mitigation-action-lifecycle-and-errors#setup#3, iot-mitigation-action-lifecycle-thing-group#task#3, iot-mitigation-action-name-length-bound#task#4, iot-mitigation-action-name-pattern-bound#task#4, iot-mitigation-action-thing-group-lifecycle#task#2 and iot-mitigation-action-thing-group-quarantine-lifecycle#task#3 - 12 steps in all).

=== Cause 2 of 3: DescribeMitigationAction reports a diverging actionId ===
AWS: Smithy DescribeMitigationAction (GET /mitigationactions/actions/{actionName}) output actionId -> MitigationActionId. Recorded behavior only: the read echoes, verbatim, the identifier the create minted for that action, so the recorded response asserts a concrete actionId value.
Emulator: 200 with every other member matching, but $.actionId is reported as a value_mismatch against the recorded identifier on 10 steps across 10 fixtures. This is the read-side half of Cause 1 and is filed separately because it is reported through its own handler and its own cluster - closing Cause 1 without re-replaying this one leaves the read path unverified.
Why: a caller that reads back an action to confirm what it created gets an id it cannot join to anything it holds.
Fix: the DescribeMitigationAction handler must serialize the actionId stored on the mitigation-action record (the one Cause 1's fix mints), not a recomputed or placeholder value.
Traces: iot-mitigation-action-crud-lifecycle#task#3 (cluster also covers iot-mitigation-action-crud-lifecycle#task#5, iot-mitigation-action-device-certificate-lifecycle#task#3, iot-mitigation-action-device-certificate-type#task#2, iot-mitigation-action-duplicate-create-error#task#3, iot-mitigation-action-enable-logging-type#task#2, iot-mitigation-action-lifecycle-and-errors#task#4, iot-mitigation-action-lifecycle-thing-group#task#4, iot-mitigation-action-thing-group-lifecycle#task#3 and iot-mitigation-action-thing-group-quarantine-lifecycle#task#4 - 10 steps in all).

=== Cause 3 of 3: UpdateMitigationAction reports a diverging actionId ===
AWS: Smithy UpdateMitigationAction (PATCH /mitigationactions/actions/{actionName}) output actionArn and actionId -> MitigationActionId. Recorded behavior only: an update does not re-mint the action's identity - the response carries the SAME actionId the create returned for that actionName.
Emulator: 200, but $.actionId is reported as a value_mismatch against the recorded identifier.
Why: a client that treats a changed actionId as a replaced resource mis-reads an in-place parameter update.
Fix: the UpdateMitigationAction handler must echo the stored record's actionId unchanged.
Traces: iot-mitigation-action-crud-lifecycle#task#4.

Note for the fixer: in the replay detail for Causes 2 and 3 the expected and actual identifier strings render alike, because the harness prints the correlated expectation; the comparison that failed is against the recorded identity. Re-replay all three bindings (they are listed in this issue's trace ids) after minting and threading a single stored actionId per action, and confirm all 23 steps pass.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 1454 passed, 104 mismatched, 26 clusters, score 93.3%. All three clusters are verdict=mismatch, expected_status 200 / actual_status 200, with empty stub_path and empty owned_by.

Cause 1 - iot-mitigation-action-crud-lifecycle#task#2, CreateMitigationAction, 200 vs 200, key $.actionId, affected_count 12:
  "$.actionId: value_mismatch (expected '<shaped-not-asserted>', got '615a2ede-319d-4119-a2bf-4f492e9a1e39')"
  divergence_key service=iot|CreateMitigationAction|status=200->200|keys=$.actionId

Cause 2 - iot-mitigation-action-crud-lifecycle#task#3, DescribeMitigationAction, 200 vs 200, key $.actionId, affected_count 10:
  "$.actionId: value_mismatch (expected '615a2ede-319d-4119-a2bf-4f492e9a1e39', got '615a2ede-319d-4119-a2bf-4f492e9a1e39')"
  divergence_key service=iot|DescribeMitigationAction|status=200->200|keys=$.actionId

Cause 3 - iot-mitigation-action-crud-lifecycle#task#4, UpdateMitigationAction, 200 vs 200, key $.actionId, affected_count 1:
  "$.actionId: value_mismatch (expected '615a2ede-319d-4119-a2bf-4f492e9a1e39', got '615a2ede-319d-4119-a2bf-4f492e9a1e39')"
  divergence_key service=iot|UpdateMitigationAction|status=200->200|keys=$.actionId

The UUID above is the representative step's value in this run and is not itself a requirement; what is required is that each mitigation action gets its own identifier of the recorded form and that every read and update of that action reports that same identifier.

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials.

Cause 1: iot.create_mitigation_action(actionName='sim2real-probe-mitigation', roleArn=<a valid 20+ char role ARN>, actionParams={'addThingsToThingGroupParams': {'thingGroupNames': ['<a group>']}}) -> 200; record $.actionId. Repeat for a SECOND, differently named action and compare the two ids. Replay iot-mitigation-action-crud-lifecycle#task#2.
Cause 2: iot.describe_mitigation_action(actionName='sim2real-probe-mitigation') -> 200; compare $.actionId with the one the create returned. Replay iot-mitigation-action-crud-lifecycle#task#3.
Cause 3: iot.update_mitigation_action(actionName='sim2real-probe-mitigation', actionParams=<changed params>) -> 200; compare $.actionId with the create's. Replay iot-mitigation-action-crud-lifecycle#task#4.
