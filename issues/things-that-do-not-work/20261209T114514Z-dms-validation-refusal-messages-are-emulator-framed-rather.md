Issue-Source: trace-sweep-divergence
Issue-Trace: data-migration-start-and-stop-refused-without-the-migration
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: data-migration-start-and-stop-refused-without-the-migration migration-project-and-data-migration-actions-unknown-identifier-rejected dms-describe-events-absent-instance-and-refused-bounds events-for-an-unused-source-identifier dms-endpoint-settings-names-as-connection-attributes metadata-model-calls-name-no-existing-project replication-instance-and-task-calls-name-no-existing-resource
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|StartDataMigration|4xx->4xx|$.__type
Issue-Key: dms|StartDataMigration|4xx->4xx|$.message
Issue-Key: dms|DescribeDataMigrations|4xx->4xx|$.message
Issue-Key: dms|DescribeEvents|4xx->4xx|$.message
Issue-Key: dms|CreateEndpoint|4xx->4xx|$.message
Issue-Key: dms|ExportMetadataModelAssessment|4xx->4xx|$.__type
Issue-Key: dms|ExportMetadataModelAssessment|4xx->4xx|$.message
Issue-Key: dms|DescribeReplicationTableStatistics|4xx->4xx|$.__type
Issue-Key: dms|DescribeReplicationTableStatistics|4xx->4xx|$.message
Issue-Key: dms|StartReplicationTaskAssessment|4xx->4xx|$.__type
Issue-Key: dms|StartReplicationTaskAssessment|4xx->4xx|$.message
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# dms validation refusal messages are emulator-framed rather than AWS wording

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDataMigration

## Description
8 causes: DMS refusals that AWS words in its own service text (or in the standard validation template with specific rendering rules) come back carrying the emulator's own framing. Status 400 is correct throughout; the message — and in three causes the error code too — is not AWS's. An error message is a requirement, so each of these is a defect in its own right.

Cause 1 of 8: StartDataMigration with an unmodelled StartType — enum value set rendered in the wrong order and under the wrong error code.
  AWS: Smithy: StartDataMigration.StartType is required and targets the enum StartReplicationMigrationTypeValue. The recorded refusal is 400 `ValidationException` whose message is the standard template with the enum set listed as DMS lists it: fixed text "1 validation error detected: Value '", the submitted value, "' at 'startType' failed to satisfy constraint: Member must satisfy enum value set: [start-replication, reload-target, resume-processing]". The bracketed set and its order are fixed text of this member's message; only the submitted value varies.
  Emulator: same status/code but the set is emitted in the model's declaration order, "[reload-target, resume-processing, start-replication]".
  Why: a client (or a test/report that asserts on the refusal text) sees a different allowed-value list than AWS returns; the member's documented value ordering is lost.
  Fix: the operation's validation / the shared enum-violation message builder — the valid-value list for a member must be emitted in the order AWS publishes for it, not sorted or model-ordered.
  Traces: data-migration-start-and-stop-refused-without-the-migration#task#3 (also migration-project-and-data-migration-actions-unknown-identifier-rejected#task#8).

Cause 2 of 8: DescribeDataMigrations filter matches nothing — message re-worded.
  AWS: recorded behavior only — 400 with the fixed text "DMS can't find Data Migrations that match the provided filters. Change the filter values, and try again." (plural, capitalised resource noun).
  Emulator: "DMS can't find data migration that match the provided filters. Change the filter values, and try again." (lowercase, singular).
  Why: the message is part of the contract clients log and assert on; the emulator's wording never appears from AWS.
  Fix: the operation's handler (its not-found refusal text).
  Traces: data-migration-start-and-stop-refused-without-the-migration#task#6.

Cause 3 of 8: DescribeEvents with an unsupported SourceType — a service-specific message replaced by the generic enum template.
  AWS: recorded behavior only for the text; Smithy: DescribeEvents.SourceType targets enum SourceType, whose only modelled value is "replication-instance". AWS refuses with 400 and its own sentence: fixed text "Invalid event source type. Valid types are 'replication-instance', 'replication-task'" — note AWS accepts/announces `replication-task` as well, so the modelled enum understates the real value set.
  Emulator: "1 validation error detected: Value '<value>' at 'sourceType' failed to satisfy constraint: Member must satisfy enum value set: [replication-instance]".
  Why: a client is told the wrong valid-value set (replication-task omitted) in wording AWS never emits.
  Fix: the operation's validation — refuse an unsupported event source type with the DMS event-source sentence rather than the shared enum-violation serializer.
  Traces: dms-describe-events-absent-instance-and-refused-bounds#task#5 (also events-for-an-unused-source-identifier#task#2).

Cause 4 of 8: CreateEndpoint with an unmodelled PostgreSQLSettings.PluginName — service message replaced by the generic enum template.
  AWS: Smithy: PostgreSQLSettings.PluginName targets PluginNameValue (values no-preference, test-decoding, pglogical). The recorded refusal is 400 with DMS's endpoint-settings sentence: fixed text "Invalid value provided for ", the settings shape name (PostgreSQLSettings), " ", the endpoint role (source), " field ", the member name as DMS spells it (pluginName).
  Emulator: "1 validation error detected: Value 'wal2json' at 'postgreSQLSettings.pluginName' failed to satisfy constraint: Member must satisfy enum value set: [no-preference, test-decoding, pglogical]".
  Why: clients that surface or match DMS's endpoint-settings diagnostics get a framework message instead, and the settings-block/field naming AWS uses is absent.
  Fix: CreateEndpoint's endpoint-settings validation.
  Traces: dms-endpoint-settings-names-as-connection-attributes#task#5.

Cause 5 of 8: ExportMetadataModelAssessment with an empty AssessmentReportTypes — wrong error code and a list rendered as a count.
  AWS: Smithy: ExportMetadataModelAssessment.AssessmentReportTypes targets AssessmentReportTypesList with @length min 1. The recorded refusal is 400 `InvalidParameterValueException` with the template rendering the offending list as its literal value: "1 validation error detected: Value '[]' at 'assessmentReportTypes' failed to satisfy constraint: Member must have length greater than or equal to 1".
  Emulator: 400 `ValidationException` and the value rendered as "'0 items'" instead of "'[]'".
  Why: the error code is unmatchable and a client parsing the offending value out of the message gets a count, not the value.
  Fix: this operation's validation (error classification) plus the shared message builder's list rendering — a list value is rendered as its bracketed literal.
  Traces: metadata-model-calls-name-no-existing-project#task#5.

Cause 6 of 8: ExportMetadataModelAssessment with a non-enum AssessmentReportTypes member — wrong path, wrong value rendering, wrong enum order.
  AWS: Smithy: AssessmentReportTypesList member targets enum AssessmentReportType (values pdf, csv). The recorded refusal is 400 whose message reports the violation on the LIST member path with the whole list as the value and a nested constraint: fixed text "1 validation error detected: Value '[html]' at 'assessmentReportTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [csv, pdf]]" — the submitted list is the variable part; the nested wording and the set order [csv, pdf] are fixed text.
  Emulator: "1 validation error detected: Value 'html' at 'assessmentReportTypes.1.member' failed to satisfy constraint: Member must satisfy enum value set: [pdf, csv]" — per-element path, bare element value, no nested constraint wrapper, reversed set.
  Why: a client reading which member failed sees a synthetic index path AWS never emits, and the announced value set differs.
  Fix: the shared validation message builder for enum violations inside a list (report at the list member, wrap in the nested "Member must satisfy constraint: [...]" form) and the enum value ordering.
  Traces: metadata-model-calls-name-no-existing-project#task#6.

Cause 7 of 8: DescribeReplicationTableStatistics with ReplicationConfigArn absent — wrong error code and the generic null-check message instead of DMS's missing-parameter sentence.
  AWS: Smithy: DescribeReplicationTableStatistics.ReplicationConfigArn is required. The recorded refusal is 400 `InvalidParameterValueException` with the DMS missing-parameter template: fixed text "The parameter ", the member name as DMS spells it (PascalCase ReplicationConfigArn), " must be provided and must not be blank."
  Emulator: 400 `ValidationException` with "1 validation error detected: Value null at 'replicationConfigArn' failed to satisfy constraint: Member must not be null".
  Why: clients cannot distinguish a missing required parameter by code, and the message names the member in the wrong case with framework wording.
  Fix: this operation's validation — required/blank checks raise InvalidParameterValueException with the DMS missing-parameter message.
  Traces: replication-instance-and-task-calls-name-no-existing-resource#task#5.

Cause 8 of 8: StartReplicationTaskAssessment with ReplicationTaskArn absent — same fault in that operation.
  AWS: Smithy: StartReplicationTaskAssessment.ReplicationTaskArn is required. Recorded: 400 `InvalidParameterValueException`, "The parameter ReplicationTaskArn must be provided and must not be blank."
  Emulator: 400 `ValidationException`, "1 validation error detected: Value null at 'replicationTaskArn' failed to satisfy constraint: Member must not be null".
  Why/Fix: as cause 7, in this operation's validation.
  Traces: replication-instance-and-task-calls-name-no-existing-resource#task#8.

No open dms issue covers any of these; the one open message issue (20261209T104213Z-dms-startreplicationtaskassessmentrun-...) is about StartReplicationTaskAssessmentRun's S3AccessDeniedFault text.

## Evidence
Expected (recorded AWS) vs actual (emulator), all HTTP 400:
1. StartDataMigration — message enum set expected "[start-replication, reload-target, resume-processing]", got "[reload-target, resume-processing, start-replication]"; __type expected 'ValidationException', got 'InvalidParameterValueException' (data-migration-start-and-stop-refused-without-the-migration#task#3)
2. DescribeDataMigrations — expected "DMS can't find Data Migrations that match the provided filters. Change the filter values, and try again.", got "DMS can't find data migration that match the provided filters. Change the filter values, and try again." (same fixture #task#6)
3. DescribeEvents — expected "Invalid event source type. Valid types are 'replication-instance', 'replication-task'", got "1 validation error detected: Value 'endpoint' at 'sourceType' failed to satisfy constraint: Member must satisfy enum value set: [replication-instance]" (dms-describe-events-absent-instance-and-refused-bounds#task#5)
4. CreateEndpoint — expected "Invalid value provided for PostgreSQLSettings source field pluginName", got "1 validation error detected: Value 'wal2json' at 'postgreSQLSettings.pluginName' failed to satisfy constraint: Member must satisfy enum value set: [no-preference, test-decoding, pglogical]" (dms-endpoint-settings-names-as-connection-attributes#task#5)
5. ExportMetadataModelAssessment — __type expected 'InvalidParameterValueException', got 'ValidationException'; value expected "'[]'", got "'0 items'" (metadata-model-calls-name-no-existing-project#task#5)
6. ExportMetadataModelAssessment — expected "... Value '[html]' at 'assessmentReportTypes' ... Member must satisfy constraint: [Member must satisfy enum value set: [csv, pdf]]", got "... Value 'html' at 'assessmentReportTypes.1.member' ... Member must satisfy enum value set: [pdf, csv]" (same fixture #task#6)
7. DescribeReplicationTableStatistics — __type expected 'InvalidParameterValueException', got 'ValidationException'; message expected "The parameter ReplicationConfigArn must be provided and must not be blank.", got "1 validation error detected: Value null at 'replicationConfigArn' failed to satisfy constraint: Member must not be null" (replication-instance-and-task-calls-name-no-existing-resource#task#5)
8. StartReplicationTaskAssessment — same shape for ReplicationTaskArn (same fixture #task#8)

Model evidence (smithy_query): StartReplicationMigrationTypeValue = [reload-target, resume-processing, start-replication]; SourceType = [replication-instance]; PluginNameValue = [no-preference, test-decoding, pglogical]; AssessmentReportTypesList @length min 1 of enum AssessmentReportType = [pdf, csv]; ReplicationConfigArn / ReplicationTaskArn required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: StartDataMigration with StartType='resume' (data-migration-start-and-stop-refused-without-the-migration#task#3) — compare the enum value set order in the message.
3. Cause 2: DescribeDataMigrations with a filter matching nothing (same fixture, task#6).
4. Cause 3: DescribeEvents with SourceType='endpoint' (dms-describe-events-absent-instance-and-refused-bounds#task#5).
5. Cause 4: CreateEndpoint with PostgreSQLSettings.PluginName='wal2json' (dms-endpoint-settings-names-as-connection-attributes#task#5).
6. Causes 5-6: ExportMetadataModelAssessment with AssessmentReportTypes=[] and then ['html'] (metadata-model-calls-name-no-existing-project#task#5 and #task#6).
7. Causes 7-8: DescribeReplicationTableStatistics and StartReplicationTaskAssessment with the required ARN member omitted (replication-instance-and-task-calls-name-no-existing-resource#task#5 and #task#8).
