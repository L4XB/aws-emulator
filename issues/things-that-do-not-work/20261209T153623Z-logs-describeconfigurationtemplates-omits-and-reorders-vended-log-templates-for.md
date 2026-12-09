Issue-Source: trace-sweep-divergence
Issue-Trace: logs-b2-delivery-source-destination-pipeline
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-b2-delivery-source-destination-pipeline logs-catalog-describe-configuration-templates
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|DescribeConfigurationTemplates|2xx->2xx|$.configurationTemplates[*]
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# DescribeConfigurationTemplates omits and reorders vended-log templates for ten service filters

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationTemplates

## Description
10 causes, all in the published vended-log configuration-template catalog that DescribeConfigurationTemplates serves. Shared fault: the emulator's catalog is emulator-authored rather than the catalog AWS publishes — whole per-service template families are absent, the entries that do exist appear in a different order and under different (logType, resourceType, deliveryDestinationType) triples than AWS's page, and the entries that are present omit modeled members (allowedFieldDelimiters, allowedSuffixPathFields, s3TablesIntegration).

AWS (all causes): Smithy: DescribeConfigurationTemplates -> DescribeConfigurationTemplatesResponse.configurationTemplates: list<ConfigurationTemplate>, filterable by service / logTypes / resourceTypes / deliveryDestinationTypes and paginated by limit (1..50) + nextToken. ConfigurationTemplate members: service, logType, resourceType, deliveryDestinationType, defaultDeliveryConfigValues, allowedFields, allowedOutputFormats, allowedActionForAllowVendedLogsDeliveryForResource, allowedFieldDelimiters, allowedSuffixPathFields, deliverySourceConfiguration, s3TablesIntegration. The catalog's CONTENTS are published reference data the model does not enumerate, so for the per-service rows below this is recorded behavior only: the recording is authoritative for which templates a given filter returns, in which order, and which members each row carries.

Why (all causes): a client that calls DescribeConfigurationTemplates to discover what it may pass to CreateDelivery / UpdateDeliveryConfiguration gets a catalog that disagrees with AWS. Templates AWS publishes are invisible (so a legal logType/resourceType pair looks unsupported), rows carry the wrong logType for a resourceType, and the absent allowedFieldDelimiters / allowedSuffixPathFields / s3TablesIntegration members make a supported delimiter, S3 suffix-path variable or S3-Tables datasource look unavailable.

Fix (all causes): the DescribeConfigurationTemplates handler's backing reference catalog (the seeded configuration-template table) plus the response serializer for the ConfigurationTemplate members it drops; the filter/order path that assembles the page.

Cause 1 of 10: the delivery-pipeline scope returns one template too many. Emulator: $.configurationTemplates[24] is present (service bedrock, logType TRACES, resourceType agentic-retrieve-stream, deliveryDestinationType XRAY) where AWS's page for this filter has no element at that index — the emulator's page length and membership differ from AWS's. Traces: logs-b2-delivery-source-destination-pipeline#task#2.

Cause 2 of 10: the aidevops/agent-space family is missing. AWS returns, as the head of the page, templates with service 'aidevops' and allowedActionForAllowVendedLogsDeliveryForResource 'aidevops:AllowVendedLogDeliveryForResource' (allowedFieldDelimiters ['\t',' ',','], allowedOutputFormats ['plain','json','w3c','parquet'], allowedSuffixPathFields ['accountid','region','resource_id','yyyy','MM','dd','HH']). Emulator: $.configurationTemplates[0]..[5] are absent (got None) — the page simply does not contain them. Traces: logs-catalog-describe-configuration-templates#task#1 (cluster also covers task#6, task#13, task#17, task#21, task#24).

Cause 3 of 10: the autoloop dataconnector family is missing. AWS returns service 'autoloop' templates for resourceType 'dataconnector' (logType ERROR_LOGS and the CWL variant) at $.configurationTemplates[3]..[20]. Emulator: those indices are absent. Traces: logs-catalog-describe-configuration-templates#task#3.

Cause 4 of 10: the bedrock family is mis-ordered and loses allowedFieldDelimiters. AWS returns at [6] service bedrock / TRACES / agentic-retrieve-stream / XRAY WITH allowedFieldDelimiters ['\t',' ',','], and at [7] bedrock / TRACES / knowledge-base / XRAY. Emulator: [6] carries the same triple but NO allowedFieldDelimiters member, and [7] is bedrock / APPLICATION_LOGS / knowledge-base / S3 instead of the TRACES row. Traces: logs-catalog-describe-configuration-templates#task#4.

Cause 5 of 10: the bedrock-agentcore family diverges across the whole page. AWS returns at [0] service bedrock-agentcore / APPLICATION_LOGS / workload-identity / S3 with allowedFieldDelimiters, allowedSuffixPathFields ['accountid','region','workload_identity_id','yyyy','MM','dd','HH'] and its documented defaultDeliveryConfigValues.recordFields order. Emulator: every index [0]..[47] of this filter's page diverges in membership/order. Traces: logs-catalog-describe-configuration-templates#task#5.

Cause 6 of 10: the eks capability log types are missing. AWS returns at [3] service eks / EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS / resourceType argocd. Emulator: [3] is eks / AUTO_MODE_BLOCK_STORAGE_LOGS / cluster — the argocd capability rows are absent and the remaining eks rows shift. Traces: logs-catalog-describe-configuration-templates#task#10.

Cause 7 of 10: the elasticloadbalancing health-check row and its S3-Tables integration are missing. AWS returns at [3] elasticloadbalancing / ALB_HEALTH_CHECK_LOGS / loadbalancer / S3 with s3TablesIntegration {datasourceName 'aws_alb', datasourceType 'health_check'} and suffixPath '{region}/{yyyy}/{MM}/{dd}/'. Emulator: [3] is ALB_ACCESS_LOGS and carries no s3TablesIntegration member at all. Traces: logs-catalog-describe-configuration-templates#task#11.

Cause 8 of 10: the elemental-inference family is missing. AWS returns service 'elemental-inference' / APPLICATION_LOGS / feed rows for the S3 and CWL destination types at [0]..[2]. Emulator: absent (got None). Traces: logs-catalog-describe-configuration-templates#task#12 (cluster also covers task#15, task#16, task#23, task#25, task#28, task#29).

Cause 9 of 10: the events TRACES rows are replaced by other rows. AWS returns at [6] events / TRACES / event-busv2 / XRAY and at [7] events / TRACES / publisher / XRAY, each with allowedFieldDelimiters. Emulator: [6] drops allowedFieldDelimiters and [7] is events / INFO_LOGS / subscriber / S3. Traces: logs-catalog-describe-configuration-templates#task#14.

Cause 10 of 10: the mediatailor organization family is missing. AWS returns mediatailor rows (allowedActionForAllowVendedLogsDeliveryForResource 'mediatailor:AllowVendedLogDeliveryForResource') at [0]..[8]. Emulator: absent. Traces: logs-catalog-describe-configuration-templates#task#18 (cluster also covers task#19, task#27).

Related open issues that do NOT cover these steps (no replay key for them): 20261207T205235Z-ec2-aws-owned-ami... and 20261209T123728Z-ssm-seeded-reference-catalogs... report the same class of defect in other services.

## Evidence
Replay of trace set simparity-wire-aws-v1, all steps status 200 -> 200 with body divergences.

logs-b2-delivery-source-destination-pipeline#task#2: $.configurationTemplates[24]: extra (expected None, got {'service': 'bedrock', 'logType': 'TRACES', 'resourceType': 'agentic-retrieve-stream', 'deliveryDestinationType': 'XRAY', ...}).

logs-catalog-describe-configuration-templates#task#1: $.configurationTemplates[0]..[5]: missing (expected the 'aidevops:AllowVendedLogDeliveryForResource' rows, got None).

#task#3: $.configurationTemplates[3]..[20]: missing (expected the autoloop 'dataconnector' ERROR_LOGS rows, got None).

#task#4: $.configurationTemplates[6]: expected bedrock/TRACES/agentic-retrieve-stream WITH allowedFieldDelimiters ['\t',' ',','], got the same triple WITHOUT allowedFieldDelimiters; [7]: expected bedrock/TRACES/knowledge-base, got bedrock/APPLICATION_LOGS/knowledge-base/S3.

#task#5: $.configurationTemplates[0]..[47] all diverge; [0] expected bedrock-agentcore/APPLICATION_LOGS/workload-identity/S3 with allowedSuffixPathFields ['accountid','region','workload_identity_id','yyyy','MM','dd','HH'].

#task#10: [3] expected eks/EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS/argocd, got eks/AUTO_MODE_BLOCK_STORAGE_LOGS/cluster.

#task#11: [3] expected elasticloadbalancing/ALB_HEALTH_CHECK_LOGS with s3TablesIntegration {datasourceName 'aws_alb', datasourceType 'health_check'}, got ALB_ACCESS_LOGS with no s3TablesIntegration.

#task#12: [0]..[2] expected the elemental-inference/feed rows, got None.

#task#14: [6]/[7] expected events/TRACES/event-busv2 and events/TRACES/publisher, got the TRACES row without allowedFieldDelimiters and events/INFO_LOGS/subscriber.

#task#18: [0]..[8] expected the mediatailor rows, got None.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture logs-b2-delivery-source-destination-pipeline step task#2 and fixture logs-catalog-describe-configuration-templates steps task#1, task#3, task#4, task#5, task#10, task#11, task#12, task#14, task#18.
3. Each step calls DescribeConfigurationTemplates with a service/logType/resourceType/destination filter and compares $.configurationTemplates element-by-element against the recorded AWS page.
4. Observe missing rows (got None), rows carrying a different logType/resourceType/deliveryDestinationType than AWS at the same index, and present rows missing allowedFieldDelimiters / allowedSuffixPathFields / s3TablesIntegration.
