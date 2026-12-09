Issue-Source: trace-sweep-divergence
Issue-Trace: rds-create-db-proxy-enum-and-name-pattern-edges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-create-db-proxy-enum-and-name-pattern-edges rds-create-db-proxy-name-and-auth-limits rds-delete-db-proxy-name-length-and-pattern-edges rds-modify-instance-insights-and-replica-mode-enum-edges rds-read-replica-insights-and-replica-mode-enum-edges
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBProxy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|CreateDBProxy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteDBProxy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|ModifyDBInstance|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|CreateDBInstanceReadReplica|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|CreateDBProxy|4xx->2xx|$.ErrorResponse
Issue-Key: rds|CreateDBProxy|4xx->2xx|status
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Constraint-violation refusals use the wrong error code, misorder enum value sets, and miss an invalid subnet

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBProxy

## Description
Six net-new causes on one service (rds), all in how the emulator refuses an input that violates a modeled constraint.

Cause 1 of 6: CreateDBProxy's EngineFamily enum refusal carries the wrong error code and renders the enum value set in the wrong order.
AWS: Smithy: CreateDBProxy.EngineFamily targets the EngineFamily enum (members MYSQL, POSTGRESQL, SQLSERVER). The recorded refusal is 400 with Error.Type Sender and Error.Code ValidationError, message "1 validation error detected: Value '<value>' at 'engineFamily' failed to satisfy constraint: Member must satisfy enum value set: [MYSQL, SQLSERVER, POSTGRESQL]" — fixed text "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]"; the quoted value and the member name come from the request, and the bracketed set is the service's own ordering, which is not the model's declaration order.
Emulator: answers code InvalidParameterValue and renders the set in a different (sorted) order.
Why: a client that branches on Error.Code takes the wrong branch, and one that parses the permitted values out of the message sees an order AWS never emits.
Fix: the CreateDBProxy validation layer's error classification (generic constraint violations are ValidationError, not InvalidParameterValue) and the enum-set renderer, which must preserve the service's ordering rather than sorting.
Traces: rds-create-db-proxy-enum-and-name-pattern-edges#task#1.

Cause 2 of 6: CreateDBProxy's name/length/pattern refusals carry Error.Code InvalidParameterValue where AWS answers ValidationError.
AWS: Smithy: CreateDBProxy.DBProxyName has @length 1..63 and @pattern ^[a-zA-Z](?:-?[a-zA-Z0-9]+)*$; the recorded refusals for those violations are 400 with Error.Code ValidationError and the same "1 validation error detected: ..." message class.
Emulator: same status and message but Error.Code InvalidParameterValue.
Why: as Cause 1 — error-code dispatch diverges for every DBProxyName constraint violation.
Fix: the same validation-layer classification.
Traces: rds-create-db-proxy-enum-and-name-pattern-edges#task#3.

Cause 3 of 6: DeleteDBProxy's name refusals carry the same wrong error code.
AWS: Smithy: DeleteDBProxy.DBProxyName carries the same @length 1..63 and @pattern constraints; the recorded refusal is 400 with Error.Code ValidationError.
Emulator: Error.Code InvalidParameterValue.
Why: as Cause 1, on the delete path.
Fix: the same validation-layer classification, reached from DeleteDBProxy.
Traces: rds-delete-db-proxy-name-length-and-pattern-edges#task#1.

Cause 4 of 6: ModifyDBInstance's DatabaseInsightsMode refusal renders the enum value set in the wrong order.
AWS: Smithy: DatabaseInsightsMode is an enum whose members are declared standard, advanced. The recorded refusal renders the set as [advanced, standard] — again the service's own ordering, not the declaration order and not sorted-by-the-emulator's-rule.
Emulator: renders [standard, advanced].
Why: a client that extracts the permitted values from the message, or asserts the message text, diverges on every databaseInsightsMode refusal.
Fix: the enum-set renderer used by the request-validation error formatter.
Traces: rds-modify-instance-insights-and-replica-mode-enum-edges#task#1.

Cause 5 of 6: CreateDBInstanceReadReplica's DatabaseInsightsMode refusal has the same misordered enum set.
AWS: as Cause 4.
Emulator: as Cause 4.
Why: as Cause 4, on the read-replica creation path.
Fix: the same renderer, reached from CreateDBInstanceReadReplica's validation.
Traces: rds-read-replica-insights-and-replica-mode-enum-edges#task#1.

Cause 6 of 6: CreateDBProxy accepts a VpcSubnetIds entry that does not exist and answers 200 instead of refusing it.
AWS: Smithy: CreateDBProxy models InvalidSubnet (httpError 400, awsQueryError code InvalidSubnet). The recorded refusal is 400 with Error.Type Sender, Error.Code InvalidSubnet and a message of the form "The subnet ID '<subnetId>' does not exist" — fixed text "The subnet ID '" and "' does not exist", with the subnet id taken from the request.
Emulator: returns 200 and creates the proxy, with no ErrorResponse at all.
Why: a client's negative test for a bad subnet passes against the emulator and fails against AWS, and the emulator holds a proxy attached to subnets that do not exist.
Fix: the CreateDBProxy handler must validate each VpcSubnetIds entry against the VPC/subnet state before creating the proxy and raise InvalidSubnet.
Traces: rds-create-db-proxy-enum-and-name-pattern-edges#task#6.

## Evidence
rds-create-db-proxy-enum-and-name-pattern-edges#task#1 CreateDBProxy: Error.Code expected 'ValidationError', got 'InvalidParameterValue'; message expected "...enum value set: [MYSQL, SQLSERVER, POSTGRESQL]", got "...enum value set: [MYSQL, POSTGRESQL, SQLSERVER]".
#task#3 CreateDBProxy: Error.Code expected 'ValidationError', got 'InvalidParameterValue'.
rds-delete-db-proxy-name-length-and-pattern-edges#task#1 DeleteDBProxy: Error.Code expected 'ValidationError', got 'InvalidParameterValue'.
rds-modify-instance-insights-and-replica-mode-enum-edges#task#1 ModifyDBInstance: message expected "...at 'databaseInsightsMode' failed to satisfy constraint: Member must satisfy enum value set: [advanced, standard]", got "[standard, advanced]".
rds-read-replica-insights-and-replica-mode-enum-edges#task#1 CreateDBInstanceReadReplica: same enum-set misordering.
rds-create-db-proxy-enum-and-name-pattern-edges#task#6 CreateDBProxy: expected 400 with Error {Type: Sender, Code: InvalidSubnet, Message: "The subnet ID '<id>' does not exist"}; got 200 and no ErrorResponse.

## Steps to Reproduce
Replay fixtures rds-create-db-proxy-enum-and-name-pattern-edges (task#1, task#3, task#6), rds-delete-db-proxy-name-length-and-pattern-edges (task#1), rds-modify-instance-insights-and-replica-mode-enum-edges (task#1) and rds-read-replica-insights-and-replica-mode-enum-edges (task#1); compare Error.Code, the enum-value-set ordering in the message, and whether the invalid subnet is refused at all.
