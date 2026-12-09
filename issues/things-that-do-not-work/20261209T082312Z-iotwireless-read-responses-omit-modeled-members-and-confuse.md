Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-device-downlink-queue-list-and-delete
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-device-downlink-queue-list-and-delete iot-wireless-gateway-event-configuration-round-trip iotwireless-gateway-certificate-and-thing-held-by-one-gateway iotwireless-gateway-thing-association-and-statistics iotwireless-wireless-gateway-thing-binding wireless-gateway-thing-association-round-trip iotwireless-multicast-group-device-disassociation-listing iotwireless-multicast-group-device-membership iotwireless-wireless-gateway-log-level-override-reset iotwireless-wireless-gateway-update-task
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|ListQueuedMessages|2xx->2xx|$.DownlinkQueueMessagesList[*].Priority
Issue-Key: iotwireless|ListQueuedMessages|2xx->2xx|$.NextToken
Issue-Key: iotwireless|ListQueuedMessages|2xx->2xx|$.DownlinkQueueMessagesList
Issue-Key: iotwireless|GetResourceEventConfiguration|2xx->2xx|$.ConnectionStatus.LoRaWAN
Issue-Key: iotwireless|GetWirelessGateway|2xx->2xx|$.ThingArn
Issue-Key: iotwireless|GetWirelessGateway|2xx->2xx|$.ThingName
Issue-Key: iotwireless|ListWirelessDevices|2xx->2xx|$.NextToken
Issue-Key: iotwireless|ListWirelessDevices|2xx->2xx|$.WirelessDeviceList[*].McGroupId
Issue-Key: iotwireless|ListWirelessDevices|2xx->2xx|$.WirelessDeviceList[*].MulticastDeviceStatus
Issue-Key: iotwireless|GetResourceLogLevel|2xx->2xx|$
Issue-Key: iotwireless|GetWirelessGatewayTask|2xx->2xx|$
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# iotwireless read responses omit modeled members and confuse absent with empty

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueuedMessages

## Description
Seven distinct read paths in the iotwireless emulator serialize a response body that is not the body AWS serves: modeled members the service always fills are omitted, members AWS omits are invented, and the absent-vs-empty distinction for a list is inverted. All seven are serializer/state-projection defects on GET paths, so every one of them is silently wrong for a client that reads the field.

Cause 1 of 7: ListQueuedMessages omits per-message Priority and omits NextToken on a full page.
AWS: recorded behavior only for Priority — DownlinkQueueMessage in the checked-in model (smithy_query shape DownlinkQueueMessage: MessageId, TransmitMode, ReceivedAt, LoRaWAN) carries no Priority member, yet the recorded 200 response for GET /wireless-devices/{Id}/data carries DownlinkQueueMessagesList[0].Priority = 5, i.e. the live service reports the queued message's downlink priority for every entry. Smithy: ListQueuedMessages output NextToken (@length 0..4096) is @paginated outputToken; the recording shows AWS emitting NextToken as the empty string on the last/only page rather than dropping the member.
Emulator: status 200, but $.DownlinkQueueMessagesList[0].Priority is missing (None) and $.NextToken is missing (None).
Why: a client reading the priority of a queued downlink gets null and cannot tell AM/UM scheduling order; a paginator that keys on the presence of NextToken sees a different shape than against AWS.
Fix: the ListQueuedMessages handler's output serializer plus the downlink-queue entry in state (the queued-message record must carry and project its priority).
Traces: iot-wireless-device-downlink-queue-list-and-delete#task#7.

Cause 2 of 7: ListQueuedMessages serves an EMPTY LIST where AWS omits the list member entirely.
AWS: recorded behavior only — after the queue is purged, the recorded 200 body has no DownlinkQueueMessagesList member at all (expected None).
Emulator: serves DownlinkQueueMessagesList: [] (type_mismatch, expected None, got []).
Why: a client that distinguishes "member absent" from "member present and empty" — the normal idiom for optional list members in this API — branches differently against the emulator than against AWS.
Fix: the ListQueuedMessages output serializer (omit the list member when there is nothing queued rather than emitting an empty array).
Traces: iot-wireless-device-downlink-queue-list-and-delete#task#9.

Cause 3 of 7: GetResourceEventConfiguration invents ConnectionStatus.LoRaWAN when no LoRaWAN connection-status topic is configured.
AWS: Smithy: GetResourceEventConfiguration output member ConnectionStatus -> ConnectionStatusEventConfiguration { LoRaWAN -> LoRaWANConnectionStatusEventNotificationConfigurations, WirelessGatewayIdEventTopic }. The recording shows AWS omitting the ConnectionStatus.LoRaWAN sub-structure (expected None) when only the gateway-id topic has been set, i.e. an unconfigured sub-structure is not materialized.
Emulator: serves $.ConnectionStatus.LoRaWAN = {"GatewayEuiEventTopic": "Disabled"}, a default block the caller never configured.
Why: a round-trip client that reads the configuration, edits it and writes it back re-submits a LoRaWAN block it never asked for, and a client asserting "no LoRaWAN topic configured" sees one.
Fix: the GetResourceEventConfiguration output serializer / event-configuration state projection — emit a sub-structure only when it holds configured state. Affects 3 steps in the cluster.
Traces: iot-wireless-gateway-event-configuration-round-trip#task#2 (also task#4, task#6).

Cause 4 of 7: GetWirelessGateway omits ThingName and ThingArn for a gateway bound to an IoT thing.
AWS: Smithy: GetWirelessGateway output members ThingName -> ThingName and ThingArn -> ThingArn. After AssociateWirelessGatewayWithThing the recorded 200 body carries both, naming the held thing (ThingArn of the form arn:aws:iot:<region>:<account>:thing/<thingName>, ThingName the associated thing's name — the recorded values are that run's generated thing name and must not be copied literally).
Emulator: both members missing (None) on every read, including immediately after a successful association.
Why: this is the only readback of the gateway/thing binding: a client cannot confirm an association it just made, cannot discover which thing holds a gateway, and "thing held by exactly one gateway" logic breaks. This cluster covers 7 steps across 4 fixtures.
Fix: the GetWirelessGateway handler's output serializer plus the wireless-gateway state record (store the associated thing name/ARN at association time and project it on read).
Traces: iotwireless-gateway-certificate-and-thing-held-by-one-gateway#task#16 (also iotwireless-gateway-thing-association-and-statistics#task#6, iotwireless-wireless-gateway-thing-binding#task#5/#task#7/#task#9, wireless-gateway-thing-association-round-trip#task#7/#task#9).

Cause 5 of 7: ListWirelessDevices omits the multicast-membership members and NextToken.
AWS: Smithy: WirelessDeviceStatistics members McGroupId (@range 1..256) and MulticastDeviceStatus (@length 0..256, doc "The status of the wireless device in the multicast group"); ListWirelessDevices output NextToken (@paginated outputToken). When the listing is filtered by multicastGroupId the recorded 200 entries carry McGroupId and MulticastDeviceStatus for each member device, and NextToken is present as the empty string.
Emulator: $.WirelessDeviceList[0].McGroupId, $.WirelessDeviceList[0].MulticastDeviceStatus and $.NextToken all missing (None).
Why: a client enumerating a multicast group's devices cannot read each device's multicast class/session status or its group slot, which is exactly what the filtered listing exists for.
Fix: the ListWirelessDevices output serializer and the multicast-membership projection in state. Affects 2 steps.
Traces: iotwireless-multicast-group-device-disassociation-listing#task#9 (also iotwireless-multicast-group-device-membership#task#11).

Cause 6 of 7: GetResourceLogLevel serves an empty object instead of the LogLevel member.
AWS: Smithy: GetResourceLogLevel output { LogLevel -> LogLevel (enum) }. With no log-level override in force the recorded 200 body still carries the LogLevel member, explicitly null.
Emulator: 200 with a body of {} — the member is not serialized at all (empty_body; expected {'LogLevel': None}).
Why: a client that reads response.LogLevel to decide whether an override is set cannot distinguish "no override" from "member not served", and a strict decoder sees a body with none of the output shape's members.
Fix: the GetResourceLogLevel handler's output serializer. Affects 2 steps.
Traces: iotwireless-wireless-gateway-log-level-override-reset#task#2 (also task#8).

Cause 7 of 7: GetWirelessGatewayTask serves an empty object instead of echoing the addressed gateway.
AWS: Smithy: GetWirelessGatewayTask output { WirelessGatewayId, WirelessGatewayTaskDefinitionId, LastUplinkReceivedAt, TaskCreatedAt, Status }. With no task outstanding the recorded 200 body still carries WirelessGatewayId set to the gateway id from the request URI label, with the task-specific members null.
Emulator: 200 with {} — not even the echoed WirelessGatewayId (empty_body).
Why: a client polling for task completion loses the correlation between the answer and the gateway it asked about, and cannot tell a no-task 200 from an unparsed body.
Fix: the GetWirelessGatewayTask handler's output serializer (always echo the request's gateway id; emit the task members only when a task exists). Affects 2 steps.
Traces: iotwireless-wireless-gateway-update-task#task#7 (also task#12).

## Evidence
Cause 1 — ListQueuedMessages, expected 200 / actual 200: $.DownlinkQueueMessagesList[0].Priority missing (expected 5, got None); $.NextToken missing (expected '', got None). [iot-wireless-device-downlink-queue-list-and-delete#task#7]
Cause 2 — ListQueuedMessages, 200/200: $.DownlinkQueueMessagesList type_mismatch (expected None, got []). [same fixture#task#9]
Cause 3 — GetResourceEventConfiguration, 200/200: $.ConnectionStatus.LoRaWAN type_mismatch (expected None, got {'GatewayEuiEventTopic': 'Disabled'}). [iot-wireless-gateway-event-configuration-round-trip#task#2, +task#4, task#6]
Cause 4 — GetWirelessGateway, 200/200: $.ThingArn missing (expected 'arn:aws:iot:us-west-2:000000000000:thing/<thingName>', got None); $.ThingName missing (expected '<thingName>', got None). 7 affected steps across 4 fixtures. [iotwireless-gateway-certificate-and-thing-held-by-one-gateway#task#16]
Cause 5 — ListWirelessDevices, 200/200: $.NextToken missing (expected '', got None); $.WirelessDeviceList[0].McGroupId missing (expected 0, got None); $.WirelessDeviceList[0].MulticastDeviceStatus missing (shaped, got None). [iotwireless-multicast-group-device-disassociation-listing#task#9, +iotwireless-multicast-group-device-membership#task#11]
Cause 6 — GetResourceLogLevel, 200/200: empty_body (expected {'LogLevel': None}, got {}). [iotwireless-wireless-gateway-log-level-override-reset#task#2, +task#8]
Cause 7 — GetWirelessGatewayTask, 200/200: empty_body (expected {'LastUplinkReceivedAt': None, 'Status': None, 'TaskCreatedAt': None, 'WirelessGatewayId': '<gatewayId>', 'WirelessGatewayTaskDefinitionId': None}, got {}). [iotwireless-wireless-gateway-update-task#task#7, +task#12]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1/2: replay iot-wireless-device-downlink-queue-list-and-delete — queue a downlink for a wireless device, then GET /wireless-devices/{Id}/data (step task#7) and compare DownlinkQueueMessagesList[0].Priority and NextToken; purge the queue and repeat (task#9), comparing whether DownlinkQueueMessagesList is absent or [].
3. Cause 3: replay iot-wireless-gateway-event-configuration-round-trip — PATCH /event-configurations/{Identifier}?identifierType=WirelessGatewayId setting only the gateway-id connection-status topic, then GET the same path (task#2) and inspect ConnectionStatus.LoRaWAN.
4. Cause 4: replay iotwireless-gateway-certificate-and-thing-held-by-one-gateway — associate a wireless gateway with an IoT thing, then GET /wireless-gateways/{Identifier}?identifierType=WirelessGatewayId (task#16) and inspect ThingName/ThingArn.
5. Cause 5: replay iotwireless-multicast-group-device-disassociation-listing — associate devices with a multicast group, then GET /wireless-devices?multicastGroupId=<id> (task#9) and inspect McGroupId / MulticastDeviceStatus / NextToken.
6. Cause 6: replay iotwireless-wireless-gateway-log-level-override-reset — GET /log-levels/{ResourceIdentifier}?resourceType=WirelessGateway with no override set (task#2) and inspect the body.
7. Cause 7: replay iotwireless-wireless-gateway-update-task — GET /wireless-gateways/{Id}/tasks with no task outstanding (task#7) and inspect the body.
