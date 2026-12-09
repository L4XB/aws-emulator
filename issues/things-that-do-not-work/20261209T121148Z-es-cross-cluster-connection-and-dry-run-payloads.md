Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-peer-domains-connection-dry-run-and-package-listing
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-peer-domains-connection-dry-run-and-package-listing
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|CreateOutboundConnection|2xx->2xx|$.ConnectionProperties
Issue-Key: es|DescribeOutboundConnections|2xx->2xx|$.Connections[*].ConnectionProperties
Issue-Key: es|DescribeInboundConnections|2xx->2xx|$.Connections[*].ConnectionStatus.Message
Issue-Key: es|DeleteInboundConnection|2xx->2xx|$.Connection.ConnectionStatus.Message
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DryRunProgressStatus.ValidationFailures
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DryRunResults.DeploymentType
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DryRunResults.Message
Issue-Key: es|DescribeDryRunProgress|2xx->2xx|$.DryRunProgressStatus.ValidationFailures
Issue-Key: es|DescribeDryRunProgress|2xx->2xx|$.DryRunResults.DeploymentType
Issue-Key: es|DescribeDryRunProgress|2xx->2xx|$.DryRunResults.Message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: cross-cluster connection and dry-run payloads omit modeled members and report Blue/Green

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOutboundConnection

## Description
The es cross-cluster connection responses drop two members AWS always serializes, and the dry-run result reports the wrong deployment type for a change AWS applies dynamically. 6 causes.

Cause 1 of 6 — CreateOutboundConnection omits ConnectionProperties.
AWS: Smithy: OutboundConnection.ConnectionProperties targets ConnectionProperties {Endpoint, CrossClusterSearch}, documented as "Properties for the outbound connection". AWS serializes it on the create response; for a DIRECT cross-cluster-search connection it reports {"CrossClusterSearch": {"SkipUnavailable": "ENABLED"}, "Endpoint": null}.
Emulator: omits the member (null).
Why: SkipUnavailable is the behavioural property of the connection — whether a search tolerates the remote cluster being down. A client that reads it to decide whether to fan out a query gets nothing and either faults or assumes the opposite default.
Fix: the OutboundConnection projection in the es crate's cross-cluster state/serializer.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#12.

Cause 2 of 6 — DescribeOutboundConnections omits ConnectionProperties on every listed connection.
AWS: as cause 1, under Connections[].ConnectionProperties.
Emulator: omits it.
Why/Fix: as cause 1, on the read path — the same projection serves both.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#13.

Cause 3 of 6 — DescribeInboundConnections omits ConnectionStatus.Message.
AWS: the inbound connection status carries a Message member; for a connection in a normal state AWS serializes it as the literal string "None" (recorded behavior only — the model does not state this).
Emulator: omits the member (JSON null / absent).
Why: a client that reads ConnectionStatus.Message unconditionally (it is always present on AWS) faults on a null, and one that tests presence to decide whether a status carries detail reaches the opposite conclusion.
Fix: the InboundConnectionStatus serializer in the es crate.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#16 (cluster also covers #task#18).

Cause 4 of 6 — DeleteInboundConnection omits the same ConnectionStatus.Message.
AWS: as cause 3, under Connection.ConnectionStatus.Message.
Emulator: omits it.
Why/Fix: as cause 3; listed separately because it is a distinct step a fixer must re-replay.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#17.

Cause 5 of 6 — UpdateDomainConfig dry run reports Blue/Green for a dynamic change and omits the Message.
AWS: Smithy: DryRunResults {DeploymentType (@length 2..128), Message (@length 0..1024, "A message corresponding to the deployment type")}, and DryRunProgressStatus.ValidationFailures is null when there are none. For a change that needs no cluster replacement AWS reports DeploymentType "DynamicUpdate" with Message "This change will be applied dynamically and will not require a blue/green deployment." (fixed text, no variable part).
Emulator: reports DeploymentType "Blue/Green", omits Message entirely, and sends ValidationFailures as [] rather than omitting it.
Why: DeploymentType is exactly what the dry run exists to tell the caller. Reporting Blue/Green makes a client schedule a maintenance window and refuse the change during business hours for an update AWS would apply in place; the missing Message removes the explanation it would show the operator.
Fix: the dry-run evaluation in the UpdateDomainConfig handler — classify the requested change and emit the matching DeploymentType/Message, and omit an empty ValidationFailures list.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#9.

Cause 6 of 6 — DescribeDryRunProgress repeats the same three defects.
AWS: as cause 5, under DryRunResults/DryRunProgressStatus.
Emulator: DeploymentType 'Blue/Green', Message absent, ValidationFailures [].
Why/Fix: as cause 5, on the polling read — the stored dry-run result is what is wrong, so both surfaces must be re-replayed.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#10.

## Evidence
Cause 1: $.ConnectionProperties: missing (expected {'CrossClusterSearch': {'SkipUnavailable': 'ENABLED'}, 'Endpoint': None}, got None).
Cause 2: $.Connections[0].ConnectionProperties: missing (same expected value, got None).
Cause 3: $.Connections[0].ConnectionStatus.Message: missing (expected 'None', got None).
Cause 4: $.Connection.ConnectionStatus.Message: missing (expected 'None', got None).
Cause 5/6: $.DryRunResults.DeploymentType expected 'DynamicUpdate', got 'Blue/Green'; $.DryRunResults.Message missing (expected 'This change will be applied dynamically and will not require a blue/green deployment.', got None); $.DryRunProgressStatus.ValidationFailures type_mismatch (expected None, got []).

## Steps to Reproduce
With two peer domains in one account/region:
1. UpdateDomainConfig with DryRun=true for a dynamically applicable change; read DryRunResults.DeploymentType / .Message and DryRunProgressStatus.ValidationFailures (opensearch-peer-domains-connection-dry-run-and-package-listing#task#9).
2. DescribeDryRunProgress for that dry-run id; read the same members (#task#10).
3. CreateOutboundConnection with ConnectionMode DIRECT and CrossClusterSearch.SkipUnavailable ENABLED; read ConnectionProperties (#task#12).
4. DescribeOutboundConnections; read Connections[0].ConnectionProperties (#task#13).
5. DescribeInboundConnections; read Connections[0].ConnectionStatus.Message (#task#16).
6. DeleteInboundConnection; read Connection.ConnectionStatus.Message (#task#17).
