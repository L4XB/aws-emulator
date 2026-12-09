Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-gateway-event-configuration-round-trip
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-gateway-event-configuration-round-trip iotwireless-multicast-group-device-membership iotwireless-wireless-device-thing-disassociation
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|GetResourceEventConfiguration|4xx->4xx|$.Message
Issue-Key: iotwireless|GetResourceEventConfiguration|4xx->4xx|$.ResourceId
Issue-Key: iotwireless|GetResourceEventConfiguration|4xx->4xx|$.ResourceType
Issue-Key: iotwireless|AssociateWirelessDeviceWithMulticastGroup|4xx->4xx|$.Message
Issue-Key: iotwireless|AssociateWirelessDeviceWithMulticastGroup|4xx->4xx|$.ResourceId
Issue-Key: iotwireless|AssociateWirelessDeviceWithMulticastGroup|4xx->4xx|$.ResourceType
Issue-Key: iotwireless|DisassociateWirelessDeviceFromThing|4xx->4xx|$.Message
Issue-Key: iotwireless|DisassociateWirelessDeviceFromThing|4xx->4xx|$.ResourceId
Issue-Key: iotwireless|DisassociateWirelessDeviceFromThing|4xx->4xx|$.ResourceType
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# iotwireless not-found refusals reword AWS messages and populate ResourceId/ResourceType

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceEventConfiguration

## Description
The emulator answers four different not-found conditions with one generic, emulator-authored ResourceNotFoundException sentence, and additionally fills ResourceId/ResourceType on exceptions where AWS leaves them null. The status (404) and the error class are right in all four; the message text and the exception's optional members are not. Smithy: ResourceNotFoundException { Message (@length 0..2048), ResourceId, ResourceType }, httpError 404 — the two id members exist but the recordings show AWS not setting them on these paths, so a client that branches on ResourceType sees a value AWS never sends.

Cause 1 of 4: GetResourceEventConfiguration for an unknown wireless gateway.
AWS: 404 ResourceNotFoundException. Message template — fixed text "Wireless Gateway with id " + the gateway id taken from the request's {Identifier} label + " doesn't exist". ResourceId and ResourceType are both absent/null.
Emulator: 404 with Message "No wireless gateway with WirelessGatewayId <id>" and with ResourceId = the requested id and ResourceType = "WirelessGateway".
Why: a client matching AWS's wording (or asserting that these members are unset for this API) misclassifies the failure.
Fix: the GetResourceEventConfiguration handler's not-found path and the shared iotwireless ResourceNotFoundException renderer (stop defaulting ResourceId/ResourceType).
Traces: iot-wireless-gateway-event-configuration-round-trip#task#8.

Cause 2 of 4: AssociateWirelessDeviceWithMulticastGroup with a MALFORMED WirelessDeviceId.
AWS: 404 ResourceNotFoundException whose message is an id-FORMAT diagnosis, not a lookup miss — fixed text "Wireless Device with Wireless Device Id format is not correct, input id should be in the following format: " followed by the id pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$. ResourceId/ResourceType null. (Recorded behavior only for the status choice: the model's WirelessDeviceId carries only @length 0..256, so the uuid shape is enforced at runtime.)
Emulator: 404 with the generic "WirelessDevice record not found" plus ResourceId = the malformed string and ResourceType = "WirelessDevice".
Why: AWS tells the caller the id is syntactically wrong; the emulator tells it the device does not exist, so a caller retries a lookup instead of fixing the id it sent.
Fix: the AssociateWirelessDeviceWithMulticastGroup handler's device-id resolution — diagnose id format before the state lookup and render the format message.
Traces: iotwireless-multicast-group-device-membership#task#12.

Cause 3 of 4: AssociateWirelessDeviceWithMulticastGroup with a WELL-FORMED but absent WirelessDeviceId.
AWS: 404 ResourceNotFoundException. Message template — fixed text "Cannot complete the step because resource is not found, with resource type " + the resource type (WirelessDevice) + ", resource Id " + the device id from the request body.
Emulator: 404 with "WirelessDevice record not found".
Why: the message carries the resource type and id a caller logs/parses; the emulator's sentence carries neither in AWS's form, and the two distinct AWS messages (Cause 2 vs Cause 3) collapse to one.
Fix: the same handler's not-found path — render AWS's "Cannot complete the step because resource is not found..." template.
Traces: iotwireless-multicast-group-device-membership#task#13.

Cause 4 of 4: DisassociateWirelessDeviceFromThing for an unknown wireless device.
AWS: 404 ResourceNotFoundException with the fixed message "wirelessDevice doesn't exist" (no variable part), ResourceId/ResourceType null.
Emulator: 404 with "WirelessDevice record not found" plus ResourceId = the requested device id and ResourceType = "WirelessDevice".
Why: same class of mismatch — wording differs and two members AWS leaves unset are populated.
Fix: the DisassociateWirelessDeviceFromThing handler's not-found path and the shared exception renderer.
Traces: iotwireless-wireless-device-thing-disassociation#task#13.

## Evidence
Cause 1 — GetResourceEventConfiguration, expected 404 / actual 404: $.Message value_mismatch (expected "Wireless Gateway with id <gatewayId> doesn't exist", got 'No wireless gateway with WirelessGatewayId <gatewayId>'); $.ResourceId type_mismatch (expected None, got '<gatewayId>'); $.ResourceType type_mismatch (expected None, got 'WirelessGateway'). [iot-wireless-gateway-event-configuration-round-trip#task#8]
Cause 2 — AssociateWirelessDeviceWithMulticastGroup, 404/404: $.Message value_mismatch (expected 'Wireless Device with Wireless Device Id format is not correct, input id should be in the following format: ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$', got 'WirelessDevice record not found'); $.ResourceId type_mismatch (expected None, got the malformed id); $.ResourceType type_mismatch (expected None, got 'WirelessDevice'). [iotwireless-multicast-group-device-membership#task#12]
Cause 3 — AssociateWirelessDeviceWithMulticastGroup, 404/404: $.Message value_mismatch (expected 'Cannot complete the step because resource is not found, with resource type WirelessDevice, resource Id <deviceId>', got 'WirelessDevice record not found'). [iotwireless-multicast-group-device-membership#task#13]
Cause 4 — DisassociateWirelessDeviceFromThing, 404/404: $.Message value_mismatch (expected "wirelessDevice doesn't exist", got 'WirelessDevice record not found'); $.ResourceId type_mismatch (expected None, got '<deviceId>'); $.ResourceType type_mismatch (expected None, got 'WirelessDevice'). [iotwireless-wireless-device-thing-disassociation#task#13]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /event-configurations/<random-uuid>?identifierType=WirelessGatewayId for a gateway id that was never created (iot-wireless-gateway-event-configuration-round-trip#task#8) and compare Message/ResourceId/ResourceType.
3. Cause 2: PUT /multicast-groups/{Id}/wireless-device with WirelessDeviceId set to a non-uuid string (iotwireless-multicast-group-device-membership#task#12).
4. Cause 3: repeat with a well-formed but non-existent uuid (same fixture, task#13).
5. Cause 4: DELETE /wireless-devices/<unknown-uuid>/thing (iotwireless-wireless-device-thing-disassociation#task#13).
