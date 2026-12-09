Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-fuota-task-device-association-round-trip
Issue-Step: task#16
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-fuota-task-device-association-round-trip iotwireless-wireless-device-thing-binding iotwireless-wireless-gateway-update-task iot-wireless-multicast-session-downlink-send
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|DisassociateWirelessDeviceFromFuotaTask|4xx->2xx|$
Issue-Key: iotwireless|DisassociateWirelessDeviceFromFuotaTask|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|DisassociateWirelessDeviceFromFuotaTask|4xx->2xx|status
Issue-Key: iotwireless|AssociateWirelessDeviceWithThing|4xx->2xx|$
Issue-Key: iotwireless|AssociateWirelessDeviceWithThing|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|AssociateWirelessDeviceWithThing|4xx->2xx|status
Issue-Key: iotwireless|CreateWirelessGatewayTask|4xx->4xx|$.Message
Issue-Key: iotwireless|CreateWirelessGatewayTask|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|CreateWirelessGatewayTask|4xx->4xx|status
Issue-Key: iotwireless|GetMulticastGroup|2xx->2xx|$
Issue-Key: iotwireless|GetMulticastGroup|2xx->2xx|$.Status
Issue-Key: iotwireless|SendDataToMulticastGroup|2xx->4xx|$.MessageId
Issue-Key: iotwireless|SendDataToMulticastGroup|2xx->4xx|status
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# iotwireless association and task guards answer success or the wrong refusal class

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateWirelessDeviceFromFuotaTask

## Description
Five state-machine defects in the iotwireless emulator: three mutating operations do not enforce the membership/uniqueness/active-task precondition AWS enforces (two answer 204 success, one refuses with the wrong class and status), and a started multicast session never leaves Session_Waiting, which in turn makes the downlink send on that group fail. These are all handler/state defects rather than serialization ones: the emulator's recorded state diverges from AWS's, so a client's control flow takes a different branch.

Cause 1 of 5: DisassociateWirelessDeviceFromFuotaTask succeeds for a device that is NOT associated with the FUOTA task.
AWS: 404 ResourceNotFoundException (Smithy: DisassociateWirelessDeviceFromFuotaTask, DELETE /fuota-tasks/{Id}/wireless-devices/{WirelessDeviceId}, success code 204, errors include ResourceNotFoundException httpError 404). Message template — fixed text "Cannot complete the step because wirelessDevice " + the device id from the {WirelessDeviceId} label + " is not associated with fuotaTask " + the task id from the {Id} label. ResourceId/ResourceType null; the x-amzn-errortype header names the exception.
Emulator: 204 with an empty body and no x-amzn-errortype header — the disassociation is treated as idempotent.
Why: a client cannot detect that it is tearing down an association that does not exist (a typo'd device id, or a double-disassociate race) and will report a FUOTA fleet as correctly unwound when it never was.
Fix: the DisassociateWirelessDeviceFromFuotaTask handler's precondition check against the FUOTA task's device-membership state.
Traces: iotwireless-fuota-task-device-association-round-trip#task#16.

Cause 2 of 5: AssociateWirelessDeviceWithThing succeeds for a device ALREADY bound to a different IoT thing.
AWS: 409 ConflictException (Smithy: AssociateWirelessDeviceWithThing, PUT /wireless-devices/{Id}/thing, success 204, ConflictException httpError 409). Fixed message, no variable part: "Wireless device already associated with another IoT thing, please call disassociate before retrying". ResourceId/ResourceType null; x-amzn-errortype present.
Emulator: 204 with an empty body — the second association silently overwrites the first.
Why: the device/thing binding is one-to-one in AWS and the API forces an explicit disassociate; the emulator lets a caller steal a device from a thing with no signal, so a client never exercises its disassociate-then-retry path and two things can both believe they hold the device.
Fix: the AssociateWirelessDeviceWithThing handler's uniqueness guard on the wireless device's thing binding in state.
Traces: iotwireless-wireless-device-thing-binding#task#11.

Cause 3 of 5: CreateWirelessGatewayTask refuses an existing active task as 409 ConflictException instead of 400 ValidationException.
AWS: 400 ValidationException (both classes are modeled on CreateWirelessGatewayTask — ValidationException httpError 400, ConflictException httpError 409 — and the recording shows AWS choosing ValidationException here). Message template — fixed text "There is an existing active task for WirelessGatewayId " + the gateway id from the {Id} label + " with task definition id " + the task-definition id of the task already in flight + " with status " + that task's current status (PENDING in the recording; the status is read from state, not a constant).
Emulator: 409 with x-amzn-errortype "ConflictException" and the message "WirelessGateway <id> already has a task for WirelessGatewayTaskDefinition <defId>" — wrong status, wrong error class, and the message drops the in-flight task's status.
Why: a client's retry/backoff policy is keyed on 4xx class — a 409 is commonly retried as a transient conflict while a 400 ValidationException is not — so the emulator sends callers into the wrong branch, and the omitted status hides which task is blocking.
Fix: the CreateWirelessGatewayTask handler's active-task guard: raise ValidationException (400) and render AWS's sentence from the stored task's definition id and status.
Traces: iotwireless-wireless-gateway-update-task#task#10.

Cause 4 of 5: a started multicast group session never reaches In_Session.
AWS: Smithy: GetMulticastGroup output Status -> MulticastGroupStatus. After StartMulticastGroupSession the group's Status advances to In_Session (recorded behavior: the fixture polls GetMulticastGroup until Status == In_Session and AWS reaches it).
Emulator: Status stays 'Session_Waiting' — the poll ran 37 attempts and was capped at 180 s without ever leaving Session_Waiting, so the step never reaches a verdict.
Why: the session lifecycle is unobservable: any client that waits for In_Session before sending class-B/C downlinks hangs forever against the emulator.
Fix: the multicast-group session state machine (the StartMulticastGroupSession handler must advance the group's status, and GetMulticastGroup must project it).
Traces: iot-wireless-multicast-session-downlink-send#task#4.

Cause 5 of 5: SendDataToMulticastGroup is refused 400 where AWS answers 201 with a MessageId.
AWS: Smithy: SendDataToMulticastGroup, POST /multicast-groups/{Id}/data, success code 201, output { MessageId -> MulticastGroupMessageId }. With an active session the recorded answer is 201 carrying a minted MessageId (the recorded value is per-run and is not a requirement).
Emulator: 400 and no MessageId member at all.
Why: the multicast downlink path cannot be exercised end to end — a client gets a validation refusal for a request AWS accepts and has no message id to correlate the downlink with. Hypothesis: the refusal follows from Cause 4 (the handler requires an active session, which the group never reaches); it is listed separately because it is its own cluster and its own wire contract (status 201 + MessageId) and must be re-replayed on its own.
Fix: the SendDataToMulticastGroup handler's session precondition and its 201/MessageId response path.
Traces: iot-wireless-multicast-session-downlink-send#task#5.

## Evidence
Cause 1 — DisassociateWirelessDeviceFromFuotaTask: status expected 404, got 204; body empty_body (expected {'Message': 'Cannot complete the step because wirelessDevice <deviceId> is not associated with fuotaTask <fuotaTaskId>', 'ResourceId': None, 'ResourceType': None}, got {}); $headers.x-amzn-errortype missing. [iotwireless-fuota-task-device-association-round-trip#task#16]
Cause 2 — AssociateWirelessDeviceWithThing: status expected 409, got 204; body empty_body (expected {'Message': 'Wireless device already associated with another IoT thing, please call disassociate before retrying', 'ResourceId': None, 'ResourceType': None}, got {}); $headers.x-amzn-errortype missing. [iotwireless-wireless-device-thing-binding#task#11]
Cause 3 — CreateWirelessGatewayTask: status expected 400, got 409; $.Message value_mismatch (expected 'There is an existing active task for WirelessGatewayId <gatewayId> with task definition id <taskDefinitionId> and status PENDING', got 'WirelessGateway <gatewayId> already has a task for WirelessGatewayTaskDefinition <taskDefinitionId>'); $headers.x-amzn-errortype shape_mismatch (got 'ConflictException'). [iotwireless-wireless-gateway-update-task#task#10]
Cause 4 — GetMulticastGroup, 200/200: $.Status value_mismatch (expected 'In_Session', got 'Session_Waiting'); $.Status poll: not in ['In_Session'] after 37 attempt(s); $ poll capped at 180s. [iot-wireless-multicast-session-downlink-send#task#4]
Cause 5 — SendDataToMulticastGroup: status expected 201, got 400; $.MessageId missing (expected a minted message id, got None). [iot-wireless-multicast-session-downlink-send#task#5]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: create a FUOTA task and a wireless device WITHOUT associating them, then DELETE /fuota-tasks/{Id}/wireless-devices/{WirelessDeviceId} (iotwireless-fuota-task-device-association-round-trip#task#16) — expect 404 ResourceNotFoundException, observe 204.
3. Cause 2: associate a wireless device with IoT thing A, then PUT /wireless-devices/{Id}/thing naming thing B (iotwireless-wireless-device-thing-binding#task#11) — expect 409 ConflictException, observe 204.
4. Cause 3: create a wireless gateway task, then POST /wireless-gateways/{Id}/tasks again while the first is PENDING (iotwireless-wireless-gateway-update-task#task#10) — expect 400 ValidationException, observe 409 ConflictException.
5. Causes 4/5: replay iot-wireless-multicast-session-downlink-send — create a ClassC multicast group, StartMulticastGroupSession, then poll GET /multicast-groups/{Id} for Status == In_Session (task#4) and POST /multicast-groups/{Id}/data (task#5).
