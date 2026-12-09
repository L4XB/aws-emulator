Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-gateway-event-configuration-round-trip
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-gateway-event-configuration-round-trip iotwireless-service-endpoint-by-gateway-protocol iotwireless-wireless-gateway-log-level-override-reset
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|UpdateResourceEventConfiguration|4xx->4xx|$.Message
Issue-Key: iotwireless|GetServiceEndpoint|4xx->4xx|$.Message
Issue-Key: iotwireless|GetResourceLogLevel|4xx->4xx|$.Message
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# iotwireless ValidationException enum messages list truncated value sets and wrong member path

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResourceEventConfiguration

## Description
Three enum-constraint refusals return the right class and status (400 ValidationException; Smithy: ValidationException { Message @length 0..2048 }, httpError 400) but a message whose rendered value set or member path differs from AWS's. The emulator builds each "Member must satisfy enum value set" sentence from the CHECKED-IN model's enum members and from its own member naming, so where the live service accepts more values than the committed model declares, or names the member differently, the sentence diverges. In this message class the fixed text is AWS's standard "<n> validation error detected: Value <'value'> at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [...]"; the variable parts are the rejected value, the member path and the service's own accepted-value list, in the service's own order.

Cause 1 of 3: UpdateResourceEventConfiguration identifierType value set omits FuotaTaskId.
AWS: recorded behavior only — the live service's accepted identifierType set is [PartnerAccountId, WirelessGatewayId, DevEui, FuotaTaskId, WirelessDeviceId, GatewayEui]; the checked-in model (smithy_query shape IdentifierType) declares only [PartnerAccountId, DevEui, GatewayEui, WirelessDeviceId, WirelessGatewayId], i.e. the model is behind the service. Message: "1 validation error detected: Value at 'identifierType' failed to satisfy constraint: Member must satisfy enum value set: [PartnerAccountId, WirelessGatewayId, DevEui, FuotaTaskId, WirelessDeviceId, GatewayEui]".
Emulator: 400, same class, but the rendered set is [PartnerAccountId, WirelessGatewayId, DevEui, WirelessDeviceId, GatewayEui] — FuotaTaskId is missing. Hypothesis: the list is generated from the committed IdentifierType enum rather than from the service's accepted set.
Why: the refusal message is the only place a caller learns which identifier types the API takes; a caller told FuotaTaskId is not a legal identifierType will not attempt a FUOTA-task event configuration at all. It also hides that the emulator very likely REFUSES identifierType=FuotaTaskId outright.
Fix: the iotwireless enum-validation renderer for identifierType (and the accepted-value set it validates against) in the UpdateResourceEventConfiguration / event-configuration validation path.
Traces: iot-wireless-gateway-event-configuration-round-trip#task#5.

Cause 2 of 3: GetServiceEndpoint serviceType value set omits CoAP and CLAIM.
AWS: recorded behavior only — accepted serviceType set is [LNS, CUPS, CoAP, CLAIM]; the checked-in WirelessGatewayServiceType enum declares only [CUPS, LNS]. Message: "1 validation error detected: Value at 'serviceType' failed to satisfy constraint: Member must satisfy enum value set: [LNS, CUPS, CoAP, CLAIM]".
Emulator: 400 with the set rendered as [LNS, CUPS].
Why: a client discovering gateway protocols from the refusal concludes CoAP/CLAIM endpoints do not exist.
Fix: the GetServiceEndpoint validation path and its enum-set renderer.
Traces: iotwireless-service-endpoint-by-gateway-protocol#task#4.

Cause 3 of 3: GetResourceLogLevel enum refusal names the member 'resourceType' instead of 'ResourceType', omits the rejected value, orders the set differently and spaces the colon differently.
AWS: message "1 validation error detected: Value 'Gateway' at 'ResourceType' failed to satisfy constraint: Member must satisfy enum value set:[FuotaTask, WirelessGateway, WirelessDevice]" — fixed text as shown, with the rejected value quoted inline, the member path reported in its shape-member form 'ResourceType' (not the httpQuery spelling), the accepted set in the order [FuotaTask, WirelessGateway, WirelessDevice], and NO space between "set:" and "[". (Smithy: GetResourceLogLevel input ResourceType -> ResourceType, httpQuery "resourceType", required; the shape is a plain string, so the accepted set is a runtime rule.)
Emulator: "1 validation error detected: Value 'Gateway' at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [WirelessDevice, WirelessGateway, FuotaTask]" — lowercase member path, reordered set, extra space after the colon.
Why: callers and test suites match these sentences literally, and the member path is what maps the error back to a request field; reporting the query-string spelling points at a different name than AWS does.
Fix: the GetResourceLogLevel validation path — report the member by its shape-member name, keep the service's value order, and use the service's exact "set:[" punctuation in the shared validation-message renderer.
Traces: iotwireless-wireless-gateway-log-level-override-reset#task#10.

## Evidence
Cause 1 — UpdateResourceEventConfiguration, expected 400 / actual 400: $.Message value_mismatch; expected "1 validation error detected: Value at 'identifierType' failed to satisfy constraint: Member must satisfy enum value set: [PartnerAccountId, WirelessGatewayId, DevEui, FuotaTaskId, WirelessDeviceId, GatewayEui]", got "...: [PartnerAccountId, WirelessGatewayId, DevEui, WirelessDeviceId, GatewayEui]". [iot-wireless-gateway-event-configuration-round-trip#task#5]
Cause 2 — GetServiceEndpoint, 400/400: expected "...Value at 'serviceType' ... enum value set: [LNS, CUPS, CoAP, CLAIM]", got "...: [LNS, CUPS]". [iotwireless-service-endpoint-by-gateway-protocol#task#4]
Cause 3 — GetResourceLogLevel, 400/400: expected "1 validation error detected: Value 'Gateway' at 'ResourceType' failed to satisfy constraint: Member must satisfy enum value set:[FuotaTask, WirelessGateway, WirelessDevice]", got "1 validation error detected: Value 'Gateway' at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [WirelessDevice, WirelessGateway, FuotaTask]". [iotwireless-wireless-gateway-log-level-override-reset#task#10]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: PATCH /event-configurations/{Identifier}?identifierType=<not-a-member> (iot-wireless-gateway-event-configuration-round-trip#task#5) and compare the rendered enum value set.
3. Cause 2: GET /service-endpoint?serviceType=<not-a-member> (iotwireless-service-endpoint-by-gateway-protocol#task#4).
4. Cause 3: GET /log-levels/{ResourceIdentifier}?resourceType=Gateway (iotwireless-wireless-gateway-log-level-override-reset#task#10) and compare the member path, value order and punctuation.
