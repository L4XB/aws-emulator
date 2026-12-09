Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iotwireless.deploy-iotwireless-destination-round-trip-update-then-stack-delete cloudformation__iotwireless.deploy-iotwireless-device-profile-round-trip-tag-update-then-stack-delete cloudformation__iotwireless.deploy-iotwireless-wireless-gateway-duplicate-eui-rejected cloudformation__iotwireless.deploy-iotwireless-wireless-gateway-round-trip-rename-then-stack-delete
Issue-Key: cloudformation__iotwireless|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::IoTWireless::* resource type, so every IoT Wireless stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::IoTWireless::Destination, AWS::IoTWireless::DeviceProfile or AWS::IoTWireless::WirelessGateway.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the destination, device profile and wireless gateway provisioned, renamed/retagged and removed with the stack, and the duplicate-EUI case refused by IoT Wireless itself.
Emulator: every CreateStack carrying one of these types is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::IoTWireless::Destination]` / `[AWS::IoTWireless::DeviceProfile]` / `[AWS::IoTWireless::WirelessGateway]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot provision LoRaWAN/IoT Wireless infrastructure through CloudFormation at all. The template is rejected during validation, so the round trips, the in-place rename, the tag update and the duplicate-GatewayEui refusal are unreachable.
Fix: the CloudFormation resource-type registry and CreateStack/UpdateStack template validator, plus AWS::IoTWireless::* provisioning handlers wired to the iotwireless service state.
Traces: all four failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the IoT Wireless resources reach CREATE_COMPLETE (or the duplicate-EUI stack rolls back with IoT Wireless's own reason).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::IoTWireless::Destination]`, `... [AWS::IoTWireless::DeviceProfile]`, `... [AWS::IoTWireless::WirelessGateway]` (x2).

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. CreateStack with a template declaring an AWS::IoTWireless::Destination, DeviceProfile or WirelessGateway.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
