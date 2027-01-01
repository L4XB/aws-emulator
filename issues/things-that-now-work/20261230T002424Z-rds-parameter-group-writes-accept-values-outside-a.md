Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-postgresql-pgaudit-log-session-classes
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-postgresql-pgaudit-log-session-classes rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|ModifyDBParameterGroup|4xx->2xx|$.ErrorResponse
Issue-Key: rds|ModifyDBParameterGroup|4xx->2xx|status
Issue-Key: rds|ModifyDBClusterParameterGroup|4xx->2xx|$.ErrorResponse
Issue-Key: rds|ModifyDBClusterParameterGroup|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# rds parameter-group writes accept values outside a parameter's allowed set (2 causes)

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBParameterGroup

## Description
ModifyDBParameterGroup and ModifyDBClusterParameterGroup store whatever ParameterValue the caller sends and answer 200. AWS validates the value against that parameter's allowed set and refuses the whole write.

AWS: 400 with Error.Type 'Sender' and Error.Code 'InvalidParameterValue', Message template:

  Invalid parameter value: <value> for: <parameterName> allowed values are: <allowedValues>

Fixed text: 'Invalid parameter value: ', ' for: ', ' allowed values are: '. Variable parts: <value> is the rejected ParameterValue from the request, <parameterName> the Parameters[n].ParameterName from the request, <allowedValues> the parameter's AllowedValues from the engine parameter catalog (Smithy: com.amazonaws.rds#Parameter.AllowedValues 'Specifies the valid range of values for the parameter'; ModifyDBParameterGroup / ModifyDBClusterParameterGroup model only DBParameterGroupNotFoundFault and InvalidDBParameterGroupStateFault, so the value refusal is the service-common InvalidParameterValue — recorded behavior for the wording). For a list-typed parameter such as pgaudit.log, each comma-separated element must be a member of the set (which includes the '-' subtraction spellings), and an element outside it makes the whole request invalid.
Emulator: 200, the group is updated, and a later DescribeDBParameters/DescribeDBClusterParameters reads back the illegal value.
Why: a client gets a success for a configuration the real service rejects, so the invalid parameter value is believed to be applied; on real AWS the same call fails and the group keeps its previous value. State diverges permanently from that point on in the session, and tests that assert the refusal see a 200.
Fix: the Modify*ParameterGroup handlers' validation — validate every submitted ParameterValue against the parameter's AllowedValues (element-wise for DataType 'list') before mutating group state, and raise InvalidParameterValue with the sentence above.

Cause 1 of 2: ModifyDBParameterGroup with pgaudit.log = a value containing 'schema', which is not in the pgaudit.log allowed set.
AWS: 400 InvalidParameterValue 'Invalid parameter value: schema for: pgaudit.log allowed values are: ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write'.
Emulator: 200 and the value is stored (visible as ParameterValue 'ddl,schema' on the next read).
Traces: rds-aurora-postgresql-pgaudit-log-session-classes#task#7; the cluster also covers rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets#task#4, #task#5 and #task#6, which are the same defect for pgaudit.log_catalog ('maybe', allowed set '0,1') and pgaudit.log_level ('fatal', allowed set 'debug5,debug4,debug3,debug2,debug1,info,notice,warning,log').

Cause 2 of 2: ModifyDBClusterParameterGroup with pgaudit.log containing the unknown subtraction element '-select'.
AWS: 400 InvalidParameterValue 'Invalid parameter value: -select for: pgaudit.log allowed values are: ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write'.
Emulator: 200, no refusal.
Traces: rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class#task#7.

## Evidence
Replay, 2 clusters:
- ModifyDBParameterGroup: status expected 400, got 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'Invalid parameter value: schema for: pgaudit.log allowed values are: ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write'}, 'RequestId': '<shaped-not-asserted>'}, got None). affected_count=4 (rds-aurora-postgresql-pgaudit-log-session-classes#task#7 plus rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets#task#4/5/6).
- ModifyDBClusterParameterGroup: status expected 400, got 200; $.ErrorResponse missing (expected Code 'InvalidParameterValue', Message 'Invalid parameter value: -select for: pgaudit.log allowed values are: ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write').
Downstream, DescribeDBParameters reads back the accepted-but-illegal values ('ddl,schema' where AWS would still hold 'ddl,role,-misc'; 'maybe' for pgaudit.log_catalog; 'fatal' for pgaudit.log_level).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateDBParameterGroup on a postgres family; call ModifyDBParameterGroup with Parameters[0]={ParameterName: 'pgaudit.log', ParameterValue: 'ddl,schema', ApplyMethod: 'immediate'}.
3. The emulator answers 200; AWS answers 400 InvalidParameterValue naming the offending element and the allowed set.
4. Repeat with pgaudit.log_catalog='maybe' and pgaudit.log_level='fatal', and with ModifyDBClusterParameterGroup and pgaudit.log='...,-select' on a cluster parameter group.
5. Re-replay rds-aurora-postgresql-pgaudit-log-session-classes (task#7) and rds-aurora-cluster-pgaudit-log-class-list-subtraction-and-unknown-class (task#7).
