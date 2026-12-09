Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-cross-cluster-inbound-reject
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-cross-cluster-inbound-reject
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|RejectInboundConnection|2xx->4xx|$.Connection
Issue-Key: opensearch|RejectInboundConnection|2xx->4xx|status
Issue-Key: opensearch|CreateOutboundConnection|2xx->2xx|$.ConnectionProperties
Issue-Key: opensearch|DescribeOutboundConnections|2xx->2xx|$.Connections[*].ConnectionProperties
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: cross-cluster reject path refuses a pending connection and omits ConnectionProperties

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RejectInboundConnection

## Description
The inbound-connection reject flow cannot complete, and the outbound connection it is built on is serialized without its properties. 3 causes.

Cause 1 of 3 — RejectInboundConnection refuses a connection AWS lets the receiver reject.
AWS: Smithy: RejectInboundConnection declares only DisabledOperationException (409) and ResourceNotFoundException (409) as refusals; the happy path answers 200 with Connection (an InboundConnection) whose ConnectionStatus.StatusCode is 'REJECTED', Message null, and whose LocalDomainInfo/RemoteDomainInfo carry the AWSDomainInformation (DomainName, OwnerId, Region) of the two domains.
Emulator: answers 409 with no Connection body at all.
Why: rejecting an unwanted cross-cluster request is the receiving account's only way to dispose of it. With the reject path refused, the inbound request stays pending forever and the receiver has no action available; a client that treats the 409 as "already rejected" also records a state the service never entered.
Fix: the RejectInboundConnection handler's state precondition — a connection in PENDING_ACCEPTANCE must be rejectable, and the response must carry the rejected InboundConnection.
Traces: opensearch-cross-cluster-inbound-reject#task#10.

Cause 2 of 3 — CreateOutboundConnection omits ConnectionProperties.
AWS: Smithy: OutboundConnection.ConnectionProperties targets ConnectionProperties {Endpoint, CrossClusterSearch}, documented as "Properties for the outbound connection". AWS serializes it on the create response; for a DIRECT cross-cluster-search connection it reports {"CrossClusterSearch": {"SkipUnavailable": "ENABLED"}, "Endpoint": null}.
Emulator: omits the member (null).
Why: SkipUnavailable is the behavioural property of the connection — whether a search tolerates the remote cluster being unavailable. A client that reads it to decide whether to fan a query out gets nothing and either faults on the null or assumes the opposite default.
Fix: the OutboundConnection projection in the opensearch crate's cross-cluster state/serializer.
Traces: opensearch-cross-cluster-inbound-reject#task#5.

Cause 3 of 3 — DescribeOutboundConnections omits ConnectionProperties on every listed connection.
AWS: as cause 2, under Connections[].ConnectionProperties.
Emulator: omits it.
Why/Fix: as cause 2, on the read path; listed separately because it is a distinct step a fixer must re-replay.
Traces: opensearch-cross-cluster-inbound-reject#task#9.

## Evidence
Cause 1: status expected 200, got 409; $.Connection missing (expected {'ConnectionId': <id>, 'ConnectionMode': 'DIRECT', 'ConnectionStatus': {'Message': None, 'StatusCode': 'REJECTED'}, 'LocalDomainInfo': {'AWSDomainInformation': {'DomainName': <local>, 'OwnerId': <account>, 'Region': <region>}}, 'RemoteDomainInfo': {'AWSDomainInformation': {...}}}, got None).
Cause 2: $.ConnectionProperties missing (expected {'CrossClusterSearch': {'SkipUnavailable': 'ENABLED'}, 'Endpoint': None}, got None).
Cause 3: $.Connections[0].ConnectionProperties missing (same expected value, got None).

## Steps to Reproduce
With two domains in one account/region:
1. CreateOutboundConnection (ConnectionMode DIRECT, CrossClusterSearch.SkipUnavailable ENABLED) and read ConnectionProperties (opensearch-cross-cluster-inbound-reject#task#5).
2. DescribeOutboundConnections and read Connections[0].ConnectionProperties (#task#9).
3. RejectInboundConnection for the matching inbound connection id while it is PENDING_ACCEPTANCE; expect 200 with Connection.ConnectionStatus.StatusCode 'REJECTED' (#task#10).
