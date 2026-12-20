Issue-Source: trace-sweep-divergence
Issue-Trace: logs-catalog-describe-configuration-templates
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-catalog-describe-configuration-templates
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|DescribeConfigurationTemplates|2xx->2xx|$.configurationTemplates[*]
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: fd15b172a6b8ad2c7f844806c27543a984740e48

# logs: DescribeConfigurationTemplates catalog omits and misreports AWS vended-log templates for aidevops, autoloop, bedrock, bedrock-agentcore, config, ec2, eks, elasticloadbalancing, events and gamelift (10 causes)

> _Note: this issue was identified against the code base at commit `fd15b172a6b8ad2c7f844806c27543a984740e48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationTemplates

## Description
DescribeConfigurationTemplates is a read-only reference catalog: for a given `service` (and optional logTypes/resourceTypes/deliveryDestinationTypes filters) CloudWatch Logs returns the fixed set of ConfigurationTemplate structures that describe which log types, resource types, delivery destination types, record fields, output formats, field delimiters, suffix-path fields and S3 Tables integrations a delivery may be created with. The emulator ships its own baked-in copy of that catalog and it does not agree with AWS's: for some services it serves NO template at all where AWS serves several, and for others it serves templates whose logType/resourceType/recordFields/allowedFields differ from AWS's. Every cause below is one `service` filter whose answer diverges; all ten share the single root fault (the baked-in catalog data), but each is a separate set of wrong or absent rows that must be corrected on its own.

This bundle carries TEN causes. A fixer must close all ten.

AWS (applies to all ten causes): Smithy services/service-com-amazonaws-cloudwatchlogs-logs-20140328 — DescribeConfigurationTemplates input {service (@length 1..255, @pattern ^[\w_-]*$), logTypes, resourceTypes, deliveryDestinationTypes, nextToken, limit (@range 1..50)}, output {configurationTemplates: ConfigurationTemplates, nextToken}, @paginated(items: configurationTemplates). ConfigurationTemplate members: service, logType (@pattern ^[\w]*$), resourceType, deliveryDestinationType (enum), defaultDeliveryConfigValues, allowedFields, allowedOutputFormats, allowedActionForAllowVendedLogsDeliveryForResource, allowedFieldDelimiters, allowedSuffixPathFields, deliverySourceConfiguration, s3TablesIntegration. The model does not enumerate the catalog's contents, so the exact rows are recorded behavior only — the recorded 200 responses are the requirement. All ten steps return HTTP 200 and the emulator also returns 200; the divergence is entirely in the body.

Cause 1 of 10 — service `aidevops`.
AWS: recorded behavior only — the response begins with a template {service: 'aidevops', deliveryDestinationType: 'S3', allowedActionForAllowVendedLogsDeliveryForResource: 'aidevops:AllowVendedLogDeliveryForResource', allowedFieldDelimiters: ['\t',' ',','], allowedOutputFormats: ['plain','json','w3c','parquet'], allowedSuffixPathFields: ['accountid','region','resource_id','yyyy','MM','dd','HH'], allowedFields covering timestamp, resource_arn (mandatory), resource_id, event_timestamp (mandatory) and the optional_* agent-space fields, defaultDeliveryConfigValues.recordFields listing resource_arn, event_timestamp and those optional_* fields with s3DeliveryConfiguration.suffixPath '{region}/{yyyy}/{MM}/{dd}/{HH}/' and enableHiveCompatiblePath false}.
Emulator: configurationTemplates[0] is absent and templates [0]..[5] all diverge for this filter.
Why: a client enumerating the templates for aidevops cannot discover the record fields and suffix-path variables it must pass to CreateDelivery, so a delivery it builds from the catalog is rejected or silently wrong.
Fix: the DescribeConfigurationTemplates reference catalog (its baked-in template table) plus the handler that filters and orders it.
Traces: logs-catalog-describe-configuration-templates#task#1 (also task#2, task#7, task#17, task#22, task#26, task#29).

Cause 2 of 10 — service `autoloop`.
AWS: recorded behavior only — among the autoloop rows is {service: 'autoloop', logType: 'INFO_LOGS', resourceType: 'datasyncengine', deliveryDestinationType: 'S3'} whose allowedFields and defaultDeliveryConfigValues.recordFields include edge_subscription_identifier, revision and edge_sync_configuration_identifier alongside resource_arn, event_timestamp, log_timestamp, transformer_arn, object_identifier, event_identifier, trace_identifier and log_message.
Emulator: the row served for that logType/resourceType drops edge_subscription_identifier, revision and edge_sync_configuration_identifier from recordFields, and templates [6]..[20] of the filtered list diverge.
Why: CreateDelivery calls built from the catalog cannot select the edge-sync record fields AWS allows.
Fix: same catalog table — the autoloop rows' allowedFields/recordFields.
Traces: logs-catalog-describe-configuration-templates#task#4.

Cause 3 of 10 — service `bedrock`.
AWS: recorded behavior only — the bedrock rows include a trace template {service: 'bedrock', logType: 'TRACES', resourceType: 'project', deliveryDestinationType: 'XRAY', allowedFields: [resource_arn, trace (mandatory)], allowedOutputFormats: [], defaultDeliveryConfigValues.recordFields: ['trace']}.
Emulator: no XRAY/TRACES row is served; the first bedrock row is instead {logType: 'RUNTIME_LOGS', resourceType: 'agentic-retrieve-stream', deliveryDestinationType: 'S3'}, and templates [6]..[17] diverge.
Why: X-Ray trace delivery for a Bedrock project is undiscoverable, so a caller cannot learn that deliveryDestinationType XRAY is permitted for it.
Fix: same catalog table — the bedrock rows (missing XRAY/TRACES entries and row ordering).
Traces: logs-catalog-describe-configuration-templates#task#5.

Cause 4 of 10 — service `bedrock-agentcore`.
AWS: recorded behavior only — the response carries 48 templates beginning with {service: 'bedrock-agentcore', logType: 'APPLICATION_LOGS', resourceType: 'workload-identity', deliveryDestinationType: 'S3', allowedSuffixPathFields: ['accountid','region','workload_identity_id','yyyy','MM','dd','HH'], allowedFields/recordFields covering resource_arn, event_timestamp, request_id, trace_id, span_id, operation_name, operation_type, start_time, end_time, duration_ms, account_id, request, response, resource, attributes, timeUnixNano, severityNumber, severityText, body, traceId, spanId}.
Emulator: templates [0]..[47] — the entire filtered list — diverge from the recorded rows.
Why: none of the agentcore log types, resource types or record fields can be discovered correctly.
Fix: same catalog table — the bedrock-agentcore rows.
Traces: logs-catalog-describe-configuration-templates#task#6.

Cause 5 of 10 — service `config`.
AWS: recorded behavior only — the response contains {service: 'config', logType: 'AWS_CONFIG_CONFIGURATION_ITEM_LOGS', resourceType: 'configuration-recorder', deliveryDestinationType: 'CWL', allowedFields: [timestamp, resourceArn, resource_id, event_timestamp, message (mandatory)], allowedOutputFormats: ['plain','json'], defaultDeliveryConfigValues: {fieldDelimiter: '', recordFields: ['message']}, s3TablesIntegration: {datasourceName: 'aws_config', datasourceType: 'configuration_item'}}.
Emulator: configurationTemplates[0] is None — the service's template is absent from the catalog entirely.
Why: a caller filtering on service=config gets no row, so AWS Config configuration-item log delivery looks unsupported and its s3TablesIntegration datasource is undiscoverable.
Fix: same catalog table — add the missing config rows.
Traces: logs-catalog-describe-configuration-templates#task#9 (also task#10, task#11, task#16).

Cause 6 of 10 — service `ec2`.
AWS: recorded behavior only — the ec2 rows include CONSOLE_LOGS templates for resourceType 'instance' in both S3 and CWL destination flavours, with allowedFields [timestamp, resource_arn (mandatory), resource_id, event_timestamp (mandatory), message (mandatory)] and recordFields ['resource_arn','event_timestamp','message'] (the S3 flavour additionally carrying allowedSuffixPathFields ['accountid','region','yyyy','MM','dd','HH'] and s3DeliveryConfiguration.suffixPath '{region}/{yyyy}/{MM}/{dd}/{HH}/').
Emulator: configurationTemplates[3], [4] and [5] are None — those CONSOLE_LOGS rows are missing.
Why: EC2 console-log delivery cannot be configured from the catalog at all.
Fix: same catalog table — add the missing ec2 CONSOLE_LOGS rows.
Traces: logs-catalog-describe-configuration-templates#task#12.

Cause 7 of 10 — service `eks`.
AWS: recorded behavior only — the eks rows start with the EKS capability log types, e.g. {logType: 'EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS', resourceType: 'argocd', deliveryDestinationType: 'S3', recordFields: resource_arn, event_timestamp, stream, level, message, error, version, component, duration}.
Emulator: configurationTemplates[0] is {logType: 'AUTO_MODE_LOAD_BALANCING_LOGS', resourceType: 'cluster'} instead, and 43 of the templates in the filtered list diverge.
Why: the ArgoCD and other capability log types are missing or misreported, so a delivery source for them cannot be created from the catalog.
Fix: same catalog table — the eks rows.
Traces: logs-catalog-describe-configuration-templates#task#14.

Cause 8 of 10 — service `elasticloadbalancing`.
AWS: recorded behavior only — the rows include the connection-log template whose allowedFields are the TLS connection-log columns (type, version, time, elb, listener, client_port, destination_port, connection_time, tls_handshake_time, received_bytes, sent_bytes, incoming_tls_alert, chosen_cert_arn, chosen_cert_serial, tls_cipher, tls_protocol_version, tls_keyexchange, domain_name, alpn_fe_protocol, alpn_be_protocol, alpn_client_preference_list, tls_connection_creation_time, all mandatory, plus the optional tls_verify_status, leaf_client_cert_subject, leaf_client_cert_validity, leaf_client_cert_serial_number) with the same list as recordFields.
Emulator: configurationTemplates[6]..[11] diverge; the connection-log row is not served as recorded.
Why: ELB connection-log delivery columns cannot be discovered, so recordFields passed to CreateDelivery are guesswork.
Fix: same catalog table — the elasticloadbalancing rows.
Traces: logs-catalog-describe-configuration-templates#task#15.

Cause 9 of 10 — service `events`.
AWS: recorded behavior only — the events rows begin with {service: 'events', logType: 'INFO_LOGS', resourceType: 'event-sourcev2', deliveryDestinationType: 'S3', recordFields: message_timestamp_ms, resource_arn, event_id, message_type, log_level, details, error}.
Emulator: configurationTemplates[0] is {logType: 'ERROR_LOGS', resourceType: 'subscriber'} with subscriber_name/request_id/invocation_id record fields instead, and templates [0],[1],[2],[6],[7],[8],[21],[22],[23] diverge.
Why: the event-source log types are missing or renamed, so EventBridge vended-log delivery is configured against a resourceType the catalog never advertises.
Fix: same catalog table — the events rows.
Traces: logs-catalog-describe-configuration-templates#task#18.

Cause 10 of 10 — service `gamelift`.
AWS: recorded behavior only — the gamelift rows include QUEUE_PLACEMENT_LOGS for resourceType 'gamesessionqueue' in both S3 and CWL flavours, allowedFields [timestamp, resource_arn (mandatory), event_timestamp (mandatory), placement_id, event_type, summary, data] and recordFields ['resource_arn','event_timestamp','placement_id','event_type','summary','data'].
Emulator: configurationTemplates[0], [1] and [2] are None — the gamelift rows are absent.
Why: GameLift queue-placement log delivery looks unsupported.
Fix: same catalog table — add the missing gamelift rows.
Traces: logs-catalog-describe-configuration-templates#task#19 (also task#20, task#21, task#28, task#30, task#33, task#34, task#36).

Related but not covering: open issues on other services' invented reference catalogs (e.g. 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md, 20261218T185735Z-ec2-10-causes-flow-logs-gateway-endpoints-multi.md) describe the same class of defect in other services and do not cover CloudWatch Logs' configuration-template catalog.

## Evidence
Replay of fixture logs-catalog-describe-configuration-templates, trace set simparity-wire-aws-v1. Every step below returned HTTP 200 as expected; only the response body diverged (verdict: mismatch).

Cause 1 (task#1, +6 affected steps) — $.configurationTemplates[0]: missing. expected {'service': 'aidevops', 'allowedActionForAllowVendedLogsDeliveryForResource': 'aidevops:AllowVendedLogDeliveryForResource', 'allowedFieldDelimiters': ['\t',' ',','], 'allowedOutputFormats': ['plain','json','w3c','parquet'], 'allowedSuffixPathFields': ['accountid','region','resource_id','yyyy','MM','dd','HH'], 'allowedFields': [timestamp, resource_arn(mandatory), resource_id, event_timestamp(mandatory), optional_account_id, optional_agent_space_id, optional_level, optional_association_id, optional_status, optional_webhook_id, optional_mcp_endpoint_url, optional_service_type, optional_service_endpoint_url, optional_service_id, optional_request_id, optional_operation, optional_task_type, optional_task_id, optional_reference, optional_error_type, optional_error_message, optional_details], 'defaultDeliveryConfigValues': {...}}; diverging keys $.configurationTemplates[0]..[5].

Cause 2 (task#4) — $.configurationTemplates[6]: missing. expected autoloop INFO_LOGS/datasyncengine with recordFields [resource_arn, event_timestamp, log_timestamp, transformer_arn, object_identifier, event_identifier, trace_identifier, edge_subscription_identifier, revision, log_message, edge_sync_configuration_identifier]; got the same logical row with recordFields [resource_arn, event_timestamp, log_timestamp, transformer_arn, object_identifier, event_identifier, trace_identifier, log_message]. Diverging keys $.configurationTemplates[6]..[20].

Cause 3 (task#5) — $.configurationTemplates[6]: missing. expected {'service':'bedrock','logType':'TRACES','resourceType':'project','deliveryDestinationType':'XRAY','allowedFields':[resource_arn, trace(mandatory)],'allowedOutputFormats':[],'defaultDeliveryConfigValues':{'recordFields':['trace']}}; got {'service':'bedrock','logType':'RUNTIME_LOGS','resourceType':'agentic-retrieve-stream','deliveryDestinationType':'S3',...}. Diverging keys $.configurationTemplates[6]..[17].

Cause 4 (task#6) — $.configurationTemplates[0]: missing. expected bedrock-agentcore APPLICATION_LOGS/workload-identity (allowedSuffixPathFields include workload_identity_id). Diverging keys: all 48 entries $.configurationTemplates[0]..[47].

Cause 5 (task#9, +3 affected steps) — $.configurationTemplates[0]: missing. expected {'service':'config','logType':'AWS_CONFIG_CONFIGURATION_ITEM_LOGS','resourceType':'configuration-recorder','deliveryDestinationType':'CWL','allowedOutputFormats':['plain','json'],'defaultDeliveryConfigValues':{'fieldDelimiter':'','recordFields':['message']},'s3TablesIntegration':{'datasourceName':'aws_config','datasourceType':'configuration_item'}}; got None.

Cause 6 (task#12) — $.configurationTemplates[3], [4], [5]: missing, got None for each. expected ec2 CONSOLE_LOGS/instance rows (S3 and CWL destination flavours).

Cause 7 (task#14) — $.configurationTemplates[0]: missing. expected eks EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS/argocd; got eks AUTO_MODE_LOAD_BALANCING_LOGS/cluster. 43 diverging indexes.

Cause 8 (task#15) — $.configurationTemplates[6]: missing. expected the elasticloadbalancing TLS connection-log template (26 allowedFields from 'type' through 'leaf_client_cert_serial_number'). Diverging keys [6]..[11].

Cause 9 (task#18) — $.configurationTemplates[0]: missing. expected events INFO_LOGS/event-sourcev2; got events ERROR_LOGS/subscriber. Diverging keys [0],[1],[2],[6],[7],[8],[21],[22],[23].

Cause 10 (task#19, +7 affected steps) — $.configurationTemplates[0], [1], [2]: missing, got None for each. expected gamelift QUEUE_PLACEMENT_LOGS/gamesessionqueue in S3 and CWL flavours.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI client at its CloudWatch Logs endpoint.
2. Call logs.DescribeConfigurationTemplates with service='aidevops'. Compare the returned configurationTemplates list against the recorded AWS response: the first template (S3, allowedActionForAllowVendedLogsDeliveryForResource 'aidevops:AllowVendedLogDeliveryForResource') is absent and entries 0-5 do not match.
3. Repeat with service='autoloop' (INFO_LOGS/datasyncengine row drops edge_subscription_identifier, revision, edge_sync_configuration_identifier from recordFields), 'bedrock' (no TRACES/XRAY row for resourceType 'project'), 'bedrock-agentcore' (all 48 entries diverge), 'eks' (first row is AUTO_MODE_LOAD_BALANCING_LOGS/cluster instead of EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS/argocd), 'elasticloadbalancing' (connection-log template missing) and 'events' (first row is ERROR_LOGS/subscriber instead of INFO_LOGS/event-sourcev2).
4. Repeat with service='config', 'ec2' and 'gamelift': the expected templates are not merely reordered, they are absent — the list has no entry at the recorded indexes at all.
5. Each call returns HTTP 200 in both AWS and the emulator; only the body diverges, so nothing surfaces as an error.
6. Re-replay fixture logs-catalog-describe-configuration-templates steps task#1, task#4, task#5, task#6, task#9, task#12, task#14, task#15, task#18 and task#19 to confirm all ten causes are closed.
