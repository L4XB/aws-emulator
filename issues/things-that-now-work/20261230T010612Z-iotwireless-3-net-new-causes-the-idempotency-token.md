Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotwireless.create-destination-existing-name-with-changed-description-conflicts iotwireless.gateway-task-definition-token-reused-with-other-name-rejected iotwireless.multicast-group-naming-deleted-gateway-rejected
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless.create-destination-existing-name-with-changed-description-conflicts|run#23|AssertionError|assert got == ("ConflictException", exists), (
Issue-Key: iotwireless.gateway-task-definition-token-reused-with-other-name-rejected|run#13|AssertionError|assert message == expected, f"conflict message was {message!r}"
Issue-Key: iotwireless.multicast-group-naming-deleted-gateway-rejected|run#15|AssertionError|raise AssertionError(f"a gateway list naming a deleted gateway was accepted: {made!r}")
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 03b89051b473acdb63989835c81631ee2340cf30

# iotwireless: 3 net-new causes - the idempotency-token conflict shadows and rewords AWS's CreateDestination/CreateWirelessGatewayTaskDefinition ConflictException messages, and CreateMulticastGroup accepts a ParticipatingGateways list naming a deleted gateway

> _Note: this issue was identified against the code base at commit `03b89051b473acdb63989835c81631ee2340cf30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDestination

## Description
Three distinct IoT Wireless control-plane defects, all reached by replaying behavioral checks against the running emulator. None is covered by an open issue: the open iotwireless issues on record (20261228T223424Z ListWirelessDevices NextToken, 20261229T213148Z Get*Profile LoRaWAN fields, 20261229T213148Z ValidationException Value segment) concern other operations and other fields.

Cause 1 of 3: CreateDestination answers the token-reuse conflict where AWS answers the resource-already-exists conflict.
AWS: Smithy (com.amazonaws.iotwireless#CreateDestination) - POST /destinations, success code 201, input Name @required (DestinationName, @length 0-128, @pattern ^[a-zA-Z0-9-_]+$), ClientRequestToken @idempotencyToken, modeled error ConflictException @httpError 409 with members Message/ResourceId/ResourceType. Recorded behavior: when CreateDestination names a destination that already exists and the request differs from the one that created it (here only Description changed) while carrying the SAME ClientRequestToken, AWS refuses it 409 ConflictException with the message "Cannot complete the step because resource already exists, with resource type Destination, resource Id <Name>". Fixed text: "Cannot complete the step because resource already exists, with resource type Destination, resource Id "; the only variable part is <Name>, taken verbatim from the request's Name member (the resource type is the literal "Destination" for this operation). The existing destination is left exactly as first created (same Arn, original Description, original Expression), and replaying the ORIGINAL request with the same token still succeeds and returns the same Arn and Name.
Emulator: the call is refused 409 ConflictException, but with the message "ClientRequestToken <token> was already used with different parameters" - i.e. the emulator's idempotency-token ledger is consulted first and its own sentence is emitted, so the resource-already-exists refusal is never reached.
Why: a client that keys retry / create-or-adopt logic on the refusal text (or that surfaces it to an operator) is told the problem is its idempotency token rather than that the destination name is taken; tooling that matches AWS's "resource already exists ... resource Id <name>" sentence to decide to GetDestination and continue instead treats the call as a token collision and regenerates the token, which on AWS would then re-refuse for the real reason. The ResourceId/ResourceType detail AWS carries for this class is likewise absent.
Fix: CreateDestination's handler/validation ordering - the name-collision precondition must be evaluated before (or instead of) the generic client-token-mismatch refusal when the request names an existing destination, and that refusal must render AWS's sentence with the request's Name.
Traces: iotwireless.create-destination-existing-name-with-changed-description-conflicts.

Cause 2 of 3: CreateWirelessGatewayTaskDefinition's reused-token ConflictException message is emulator-authored.
AWS: Smithy (com.amazonaws.iotwireless#CreateWirelessGatewayTaskDefinition) - POST /wireless-gateway-task-definitions, success code 201, ClientRequestToken @idempotencyToken (@length 1-64, @pattern ^[a-zA-Z0-9-_]+$), modeled error ConflictException @httpError 409. Recorded behavior: a ClientRequestToken already used for one task definition, re-sent with a DIFFERENT Name, is refused 409 ConflictException with the fixed message "Failed to Create Task Definition due to conflicting record with the same client request token" - the message is entirely fixed text with no variable parts (it does not name the token, the id or the name). Nothing is created, the definition holding the token keeps its original Name, and the same request under a fresh token succeeds with a new Id.
Emulator: the code is correct (ConflictException) but the message is "ClientRequestToken <token> was already used with different parameters" - the emulator's own generic sentence, interpolating the token value AWS never puts in this message.
Why: the message is part of the refusal contract; a client or log-matcher keyed on AWS's sentence does not recognize the emulator's, and the emulator additionally leaks the caller's token into an error body AWS keeps free of it.
Fix: CreateWirelessGatewayTaskDefinition's handler/refusal rendering - this operation's token-conflict sentence is its own fixed text, not the crate's shared "already used with different parameters" string.
Traces: iotwireless.gateway-task-definition-token-reused-with-other-name-rejected.

Cause 3 of 3: CreateMulticastGroup does not check that LoRaWAN.ParticipatingGateways.GatewayList names existing wireless gateways.
AWS: Smithy (com.amazonaws.iotwireless#CreateMulticastGroup) - POST /multicast-groups, success code 201, LoRaWAN @required (LoRaWANMulticast, carrying ParticipatingGateways.GatewayList), modeled error ResourceNotFoundException @httpError 404 with members Message/ResourceId/ResourceType ("Resource does not exist."). Recorded behavior: a GatewayList naming a LIVE gateway is accepted and reads back from GetMulticastGroup; once that gateway is deleted (confirmed gone by GetWirelessGateway answering ResourceNotFoundException), the same list is refused 404 ResourceNotFoundException with the message "CreateMulticastGroup-<account> wireless gateway doesn't exist, wireless gateway ID = <gatewayId>". Fixed text: "CreateMulticastGroup-", then " wireless gateway doesn't exist, wireless gateway ID = "; the variable parts are the caller's account id and the offending gateway id taken from the request's GatewayList. No multicast group is created by the refused request.
Emulator: the request is ACCEPTED - HTTP 201 with an Arn (arn:<partition>:iotwireless:<region>:<account>:MulticastGroup/<uuid>) and an Id - so a multicast group referencing a gateway that does not exist is created and leaks into ListMulticastGroups.
Why: referential integrity AWS enforces at create time is lost. Clients that rely on the 404 to detect a stale gateway id in their configuration get a silent success, and the account accumulates multicast groups whose ParticipatingGateways point at deleted gateways - a state real IoT Wireless cannot reach, which later downlink/association logic built against AWS does not expect.
Fix: CreateMulticastGroup's validation/state lookup (services/service-com-amazonaws-iotwireless-iotwireless/src/ops/create_multicast_group.rs) - resolve every id in LoRaWAN.ParticipatingGateways.GatewayList against wireless-gateway state before minting the group, and refuse with ResourceNotFoundException naming the missing gateway, creating nothing.
Traces: iotwireless.multicast-group-naming-deleted-gateway-rejected.

## Evidence
Cause 1 - iotwireless.create-destination-existing-name-with-changed-description-conflicts:
  expected: ('ConflictException', 'Cannot complete the step because resource already exists, with resource type Destination, resource Id <Name>')
  actual:   ('ConflictException', 'ClientRequestToken tok-spent-8e7fa66e1686 was already used with different parameters')
  AssertionError: the existing name sent with a changed description was refused with ('ConflictException', 'ClientRequestToken tok-spent-8e7fa66e1686 was already used with different parameters'). The token value shown is this run's generated token and is not part of the requirement.

Cause 2 - iotwireless.gateway-task-definition-token-reused-with-other-name-rejected:
  expected message: 'Failed to Create Task Definition due to conflicting record with the same client request token'
  actual message:   'ClientRequestToken 18217ad6-3644-4326-b760-2a6d0a7b5d54 was already used with different parameters'
  AssertionError: conflict message was 'ClientRequestToken 18217ad6-... was already used with different parameters'. The error code was ConflictException as modeled; only the message diverges. The UUID is this run's token.

Cause 3 - iotwireless.multicast-group-naming-deleted-gateway-rejected:
  expected: 404 ResourceNotFoundException, message "CreateMulticastGroup-<account> wireless gateway doesn't exist, wireless gateway ID = <gatewayId>"
  actual:   HTTP 201 success - {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Arn': 'arn:aws:iotwireless:us-west-2:000000000000:MulticastGroup/5bdcfe84-036a-4ba1-a26e-20357b3dc566', 'Id': '5bdcfe84-036a-4ba1-a26e-20357b3dc566'}
  AssertionError: a gateway list naming a deleted gateway was accepted. The ARN/Id/region/account shown are this run's values; the requirement is the refusal, not these values. The check first confirms the gateway is gone via GetWirelessGateway -> ResourceNotFoundException, so this is not a lagging delete.

## Steps to Reproduce
Cause 1: CreateRole a role iotwireless.amazonaws.com may assume; CreateDestination(Name=N, ExpressionType=MqttTopic, Expression=T, Description='uplinks for the first request', RoleArn=R, ClientRequestToken=K) -> 201. Call CreateDestination again with the identical request except Description='uplinks for a changed request' and the SAME ClientRequestToken=K. AWS: 409 ConflictException 'Cannot complete the step because resource already exists, with resource type Destination, resource Id N'. Emulator: 409 ConflictException 'ClientRequestToken K was already used with different parameters'. Then GetDestination(Name=N) must still show the original Description/Expression/Arn, and replaying the ORIGINAL request with token K must return the same Arn/Name.

Cause 2: Create an S3 bucket plus a role iotwireless may assume to read it. CreateWirelessGatewayTaskDefinition(AutoCreateTasks=false, Name=A, ClientRequestToken=K, Update={UpdateDataSource=s3://bucket/firmware/station-5.1.bin, UpdateDataRole=R, LoRaWAN={...}}) -> 201. Re-send the same request with Name=B and the SAME ClientRequestToken=K. AWS: 409 ConflictException 'Failed to Create Task Definition due to conflicting record with the same client request token'. Emulator: 409 ConflictException 'ClientRequestToken K was already used with different parameters'. GetWirelessGatewayTaskDefinition(Id=first) must still read Name=A; the same request under a new token must create a second definition.

Cause 3: CreateWirelessGateway(Name=G, LoRaWAN={GatewayEui=<16 hex>, RfRegion=US915}) -> gateway id GID. CreateMulticastGroup(Name=L, LoRaWAN={RfRegion=US915, DlClass=ClassC, ParticipatingGateways={GatewayList=[GID], TransmissionInterval=500}}) -> 201 and GetMulticastGroup echoes GatewayList=[GID]; delete that group. DeleteWirelessGateway(Id=GID) and poll GetWirelessGateway(Identifier=GID, IdentifierType=WirelessGatewayId) until ResourceNotFoundException. Now CreateMulticastGroup(Name=M, LoRaWAN={... GatewayList=[GID] ...}). AWS: 404 ResourceNotFoundException "CreateMulticastGroup-<account> wireless gateway doesn't exist, wireless gateway ID = GID" and no group created. Emulator: 201 with Arn/Id, and the group appears in ListMulticastGroups under name M.
