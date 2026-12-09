Issue-Source: trace-sweep-divergence
Issue-Trace: glue-dynamodb-connection-test-and-delete
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-dynamodb-connection-test-and-delete glue-integration-table-properties-target-override-lifecycle glue-integration-table-properties-update-changes-named-fields
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateConnection|2xx->2xx|$
Issue-Key: glue|TestConnection|2xx->4xx|$
Issue-Key: glue|TestConnection|2xx->4xx|status
Issue-Key: glue|GetConnection|2xx->2xx|$.Connection.AuthenticationConfiguration
Issue-Key: glue|GetConnection|2xx->2xx|$.Connection.CompatibleComputeEnvironments
Issue-Key: glue|GetConnection|2xx->2xx|$.Connection.ConnectionSchemaVersion
Issue-Key: glue|GetConnection|2xx->2xx|$.Connection.Status
Issue-Key: glue|CreateIntegrationTableProperties|2xx->2xx|$
Issue-Key: glue|CreateIntegrationTableProperties|4xx->2xx|$
Issue-Key: glue|CreateIntegrationTableProperties|4xx->2xx|status
Issue-Key: glue|GetIntegrationTableProperties|2xx->2xx|$.TargetTableConfig.PartitionSpec
Issue-Key: glue|GetIntegrationTableProperties|2xx->2xx|$.TargetTableConfig.TargetTableName
Issue-Key: glue|GetIntegrationTableProperties|2xx->2xx|$.TargetTableConfig.UnnestSpec
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue connection and integration-table-properties writes answer empty bodies and drop stored fields

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnection

## Description
Six causes, one shared fault: these write operations answer an EMPTY 200 body where AWS returns modelled members, never record the status/schema-version/target-config state the response implies, and therefore also mis-answer the follow-up read and the duplicate-create refusal.

AWS (general): a Glue write returns the members its output shape declares, and the created object's status is observable on the follow-up read (Smithy: CreateConnectionResponse.CreateConnectionStatus targets the ConnectionStatus enum — READY | IN_PROGRESS | FAILED; Connection declares Status (ConnectionStatus), AuthenticationConfiguration, CompatibleComputeEnvironments (ComputeEnvironmentList) and ConnectionSchemaVersion @range min 1 max 2, where "Version 2 supports properties for specific compute environments").

Emulator (general): the write returns {}, and the state it should have derived (connection status/schema version/auth config, the table-properties target override) is absent, so reads omit members and the duplicate-create check cannot fire.

Why: a client that reads CreateConnectionStatus to decide whether to poll gets nothing; a client that reads Connection.Status/ConnectionSchemaVersion to pick v1 vs v2 connection properties mis-selects; a connection that AWS can test is reported untestable; and an integration table-properties override that AWS stores and returns is silently lost or returned stale, with the duplicate create succeeding where AWS refuses.

Fix: the CreateConnection / CreateIntegrationTableProperties handlers and their output serializers (emit the modelled members), the connection state (status, schema version 2, authentication configuration, compatible compute environments), the TestConnection handler's success path, and the integration-table-properties state so updates and duplicate detection see the stored override.

Cause 1 of 6: CreateConnection returns {} — AWS returns CreateConnectionStatus "READY" for this connection type. Trace: glue-dynamodb-connection-test-and-delete#task#1.
Cause 2 of 6: TestConnection on that connection is refused — AWS answers 200 with an empty body; the emulator answers 400 InvalidInputException "Unable to connect to the DYNAMODB data source.". Trace: glue-dynamodb-connection-test-and-delete#task#2.
Cause 3 of 6: GetConnection omits Connection.AuthenticationConfiguration (AWS returns AuthenticationType "IAM" for this connection), Connection.CompatibleComputeEnvironments and Connection.Status ("READY"), and reports ConnectionSchemaVersion 1 where AWS reports 2. Trace: glue-dynamodb-connection-test-and-delete#task#3.
Cause 4 of 6: CreateIntegrationTableProperties returns {} — AWS echoes ResourceArn, TableName and the TargetTableConfig it stored (PartitionSpec, TargetTableName, UnnestSpec). Trace: glue-integration-table-properties-target-override-lifecycle#task#6.
Cause 5 of 6: a second CreateIntegrationTableProperties for the same resource/table is accepted with an empty 200 — AWS refuses with 400 AlreadyExistsException, Message "The table property already exists for resource arn: <resourceArn> and source table name: <tableName>. Please use the UpdateIntegrationTableProperties API to modify the property." (fixed text with the resource ARN and source table name from the request). Trace: glue-integration-table-properties-target-override-lifecycle#task#8.
Cause 6 of 6: GetIntegrationTableProperties after an update returns the PRE-update override — PartitionSpec omitted entirely, TargetTableName still the old value, UnnestSpec "TOPLEVEL" instead of the updated "FULL". Trace: glue-integration-table-properties-update-changes-named-fields#task#5.

## Evidence
Cause 1: $ empty_body — expected {CreateConnectionStatus: 'READY'}, got {}.
Cause 2: status expected 200 with empty body, got 400 {__type: 'InvalidInputException', Message: 'Unable to connect to the DYNAMODB data source.'}.
Cause 3: $.Connection.AuthenticationConfiguration missing (expected {AuthenticationType: 'IAM'}); $.Connection.CompatibleComputeEnvironments missing (expected ['SPARK']); $.Connection.Status missing (expected 'READY'); $.Connection.ConnectionSchemaVersion expected 2, got 1.
Cause 4: $ empty_body — expected {ResourceArn, TableName, TargetTableConfig{PartitionSpec, TargetTableName, UnnestSpec}}, got {}.
Cause 5: status expected 400, got 200; $ empty_body — expected {__type: 'AlreadyExistsException', Message: 'The table property already exists for resource arn: <arn> and source table name: <table>. Please use the UpdateIntegrationTableProperties API to modify the property.'}, got {}.
Cause 6: $.TargetTableConfig.PartitionSpec missing (expected the updated identity spec); $.TargetTableConfig.TargetTableName expected the _v2 name, got the _v1 name; $.TargetTableConfig.UnnestSpec expected 'FULL', got 'TOPLEVEL'.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-dynamodb-connection-test-and-delete#task#1, #task#2 and #task#3; glue-integration-table-properties-target-override-lifecycle#task#6 and #task#8; glue-integration-table-properties-update-changes-named-fields#task#5.
