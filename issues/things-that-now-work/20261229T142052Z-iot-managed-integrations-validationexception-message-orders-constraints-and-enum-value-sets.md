Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-connector-destination-name-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-connector-destination-name-length-bounds iot-managed-integrations-managed-thing-capability-report-version-bounds iot-managed-integrations-schema-version-format-and-filter-validation
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|CreateConnectorDestination|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|CreateManagedThing|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|GetSchemaVersion|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|ListSchemaVersions|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# ValidationException message orders constraints and enum value sets wrongly

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnectorDestination

## Description
This issue bundles FOUR causes, all one fault: the emulator's shared ValidationException message renderer emits the right set of constraint clauses but in the wrong ORDER, so the message text diverges from AWS even though status (400) and error type match. All four causes must be fixed and re-replayed before this issue is closed.

Cause 1 of 4 - CreateConnectorDestination, member 'name' violating BOTH pattern and length.
AWS: Smithy: CreateConnectorDestination.Name -> ConnectorDestinationName, @length min 1 max 128, @pattern ^[A-Za-z0-9-_ ]+$; error ValidationException (httpError 400). When one member violates several constraints, AWS emits one aggregated message whose fixed text is "<N> validation errors detected: " followed by one "Value at '<member>' failed to satisfy constraint: <clause>" per violation joined by "; ", and the PATTERN clause precedes the LENGTH clause. The variable parts are N, the member path, and the pattern/limit taken from the model; the recording shows the pattern rendered without its ^...$ anchors. Recorded 400 body: "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_ ]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: same status, same two clauses, inverted order - length-greater-than-or-equal first, pattern second.
Why: clients and test suites that assert on the ValidationException message (and humans reading it) see a message AWS never produces; any consumer matching the leading clause of the message mis-classifies which constraint failed.
Fix: the shared request-validation layer that collects constraint violations and renders the aggregated ValidationException message - order per-member violations pattern-before-length rather than in the order the checks happen to run.
Traces: iot-managed-integrations-connector-destination-name-length-bounds#task#3.

Cause 2 of 4 - CreateManagedThing, member 'capabilityReport.version' violating BOTH pattern and length.
AWS: Smithy: CreateManagedThing.CapabilityReport -> CapabilityReport.version, required, @length min 1 max 10, @pattern ^1\.0\.0$; error ValidationException (400). Same aggregation rule as Cause 1, pattern clause first: "2 validation errors detected: Value at 'capabilityReport.version' failed to satisfy constraint: Member must satisfy regular expression pattern: 1\.0\.0; Value at 'capabilityReport.version' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text is the "<N> validation errors detected:"/"Value at ... failed to satisfy constraint:" scaffolding; the member path and the pattern/limit are the variable parts, and the nested member is addressed with a dotted path from the top-level input member.
Emulator: same two clauses with length first, pattern second.
Why: as Cause 1, and it confirms the ordering defect is in the shared renderer rather than in one operation's validation.
Fix: same shared validation/message-rendering component as Cause 1.
Traces: iot-managed-integrations-managed-thing-capability-report-version-bounds#task#2 (cluster also covers task#4).

Cause 3 of 4 - GetSchemaVersion, 'format' enum value set order.
AWS: Smithy: GetSchemaVersion.Format -> SchemaVersionFormat (enum), bound @httpQuery "Format"; error ValidationException (400). Message fixed text: "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". Recorded response renders the value list as [ZCL, CONNECTOR, AWS]. The model declares the enum as AWS, ZCL, CONNECTOR, so the order AWS prints is NOT the model's declaration order - recorded behavior only for the ordering itself; the list membership is the model's.
Emulator: 400 with "...Member must satisfy enum value set: [AWS, ZCL, CONNECTOR]" - the model declaration order.
Why: the message body differs from AWS for every rejected enum value on this member, so message assertions fail and the emulator cannot be used to pin client-side error handling.
Fix: the enum-constraint branch of the same validation message renderer - the rendered value list must follow the service's own ordering for that enum, not the model's member order.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#1 (cluster also covers task#2).

Cause 4 of 4 - ListSchemaVersions, 'type' enum value set order.
AWS: Smithy: ListSchemaVersions.Type -> SchemaVersionType (enum), required, @httpLabel; error ValidationException (400). Same fixed text as Cause 3; recorded value list is [definition, capability] while the model declares capability, definition - again recorded behavior only for the ordering.
Emulator: 400 with "...Member must satisfy enum value set: [capability, definition]".
Why: as Cause 3.
Fix: same enum-constraint rendering path as Cause 3.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#5 (cluster also covers task#6).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 4 mismatch clusters (status matched, $.Message diverged):

1) CreateConnectorDestination / iot-managed-integrations-connector-destination-name-length-bounds#task#3 - 400 vs 400:
   expected $.Message: "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_ ]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual   $.Message: "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_ ]+"

2) CreateManagedThing / iot-managed-integrations-managed-thing-capability-report-version-bounds#task#2 (also task#4) - 400 vs 400:
   expected: "2 validation errors detected: Value at 'capabilityReport.version' failed to satisfy constraint: Member must satisfy regular expression pattern: 1\.0\.0; Value at 'capabilityReport.version' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual:   same clauses, length clause first, pattern clause second

3) GetSchemaVersion / iot-managed-integrations-schema-version-format-and-filter-validation#task#1 (also task#2) - 400 vs 400:
   expected: "1 validation error detected: Value at 'format' failed to satisfy constraint: Member must satisfy enum value set: [ZCL, CONNECTOR, AWS]"
   actual:   "1 validation error detected: Value at 'format' failed to satisfy constraint: Member must satisfy enum value set: [AWS, ZCL, CONNECTOR]"

4) ListSchemaVersions / iot-managed-integrations-schema-version-format-and-filter-validation#task#5 (also task#6) - 400 vs 400:
   expected: "1 validation error detected: Value at 'type' failed to satisfy constraint: Member must satisfy enum value set: [definition, capability]"
   actual:   "1 validation error detected: Value at 'type' failed to satisfy constraint: Member must satisfy enum value set: [capability, definition]"

Model cross-check (smithy_query shape): SchemaVersionFormat values = [AWS, ZCL, CONNECTOR]; SchemaVersionType values = [capability, definition] - i.e. the emulator prints model order, AWS does not.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the booted emulator.
2. Cause 1: POST /connector-destinations with Name = "" (empty, violating both @length min 1 and @pattern ^[A-Za-z0-9-_ ]+$) and a valid CloudConnectorId/AuthConfig; compare $.Message clause order with fixture iot-managed-integrations-connector-destination-name-length-bounds step task#3.
3. Cause 2: POST /managed-things with CapabilityReport.version violating both ^1\.0\.0$ and @length min 1; compare with iot-managed-integrations-managed-thing-capability-report-version-bounds task#2 and task#4.
4. Cause 3: GET /schema-versions/{Type}/{SchemaVersionedId}?Format=<value not in the enum>; compare the bracketed value list with iot-managed-integrations-schema-version-format-and-filter-validation task#1/task#2.
5. Cause 4: GET /schema-versions/{Type} with Type set to a value outside the enum; compare the bracketed value list with the same fixture's task#5/task#6.
