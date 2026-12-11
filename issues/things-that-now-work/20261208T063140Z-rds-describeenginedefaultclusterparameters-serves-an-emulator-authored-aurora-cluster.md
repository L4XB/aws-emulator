Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-parameter-group-lifecycle-and-engine-defaults
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-parameter-group-lifecycle-and-engine-defaults
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].DataType
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].Description
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].MinimumEngineVersion
Issue-Related: 20261206T153902Z-rds-2-net-new-causes-orderable-option-rows.md
Issue-Related: 20261208T011211Z-rds-7-catalog-reads-serve-emulator-authored-parameter.md
Issue-Commit: 385a7f107c41511ac90e6de26b3c561dae0ee6ab

# rds DescribeEngineDefaultClusterParameters serves an emulator-authored Aurora cluster parameter table that misaligns from Parameter[11] on

> _Note: this issue was identified against the code base at commit `385a7f107c41511ac90e6de26b3c561dae0ee6ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
ONE net-new cause (Cause 1 of 1) on service `rds`, in the Aurora cluster engine-default parameter catalog read. The replay cluster is reported by replay_wire_corpus with an EMPTY `owned_by` and an EMPTY `stub_path` — no open issue carries its replay key. Open issues that look adjacent but do NOT cover this cluster/step: `20261208T011211Z-rds-7-catalog-reads-serve-emulator-authored-parameter.md` (its Issue-Keys for this operation are Parameter[*].ParameterName and Parameter[*].ParameterValue, filed off fixture `rds-catalog-describe-db-major-engine-versions`), `20261206T153902Z-rds-2-net-new-causes-orderable-option-rows.md` and `20261205T211429Z-rds-3-net-new-catalog-and-parameter-read.md` (orderable-option rows, reserved-instance offerings, and DescribeDBParameters over-reporting), and `20261201T145506Z-cloudformation-rds-an-aws-rds-dbparametergroup-s-declared.md` (declared parameters not reported under Source='user'). This cause is a different cluster on a different fixture step and is filed here rather than assumed covered.

=== Cause 1 of 1: the engine-default cluster parameter rows are locally authored, so names, descriptions, data types and minimum engine versions shift out of position from index 11 onward ===
AWS: Smithy DescribeEngineDefaultClusterParameters(DBParameterGroupFamily @required String, Filters, MaxRecords, Marker) -> DescribeEngineDefaultClusterParametersResult{EngineDefaults}; models NO errors; @paginated(items=EngineDefaults.Parameters, inputToken=Marker, outputToken=EngineDefaults.Marker, pageSize=MaxRecords). Smithy com.amazonaws.rds#EngineDefaults models DBParameterGroupFamily, Marker and Parameters (ParametersList); com.amazonaws.rds#Parameter models ParameterName ('The name of the parameter'), ParameterValue, Description ('Provides a description of the parameter'), Source, ApplyType, DataType ('Specifies the valid data type for the parameter'), AllowedValues, IsModifiable, MinimumEngineVersion ('The earliest engine version to which the parameter can apply'), ApplyMethod and SupportedEngineModes ('The valid DB engine modes'). WHICH parameters a DB parameter group family defines, in which order, and each row's description, data type, minimum engine version and supported engine modes, is recorded behavior only — it is AWS's published per-family default parameter table, identical for every caller and every account. The recording shows a 200 whose EngineDefaults.Parameters list enumerates the family's parameters in AWS's catalog order with AWS's own description strings, so each index holds one specific parameter.
Emulator: answers 200 with a well-formed Query-protocol envelope, but the row list is a locally authored table that no longer agrees with AWS's from Parameter[11] onward, so rows are both re-worded and positionally shifted. At Parameter[11] it serves ParameterName 'aurora_parallel_query' where AWS has 'aurora_read_replica_read_committed', Description 'Turns on parallel query for the DB cluster.' where AWS has 'Enable support for ANSI SQL Read Committed isolation level on Aurora reader nodes', and MinimumEngineVersion '5.7.mysql_aurora.2.09.0' where AWS has '5.7.mysql_aurora.2.07.0'. At Parameter[15] it serves ParameterName 'autocommit' with Description 'Sets the autocommit mode' and DataType 'boolean' where AWS has 'aws_default_comprehend_role' with Description 'Default IAM role ARN used for integration with AWS Comprehend' and DataType 'string'. At Parameter[16] the ParameterName, Description and SupportedEngineModes.member all diverge (AWS Description 'Default IAM role ARN used to access AWS Lambda Service'); Parameter[17] diverges in ParameterName and Description, and Parameter[18] and Parameter[19] in Description. Parameter[12] is the same parameter in both but the emulator drops a word from AWS's description: it serves 'IAM role ARN used to select into AWS S3' where AWS publishes 'IAM role ARN used to select data into AWS S3'. Every one of these strings is FIXED catalog text for the requested family — none of it is a per-request, per-run or per-account value, and the request carries only DBParameterGroupFamily, so there is no variable part for the emulator to interpolate.
Why: a client reads this operation to discover what it may tune on an Aurora cluster before it writes a DB cluster parameter group. Because the rows are shifted, the metadata a client reads at a given position belongs to a different parameter than the one named there, so it validates a value against the wrong DataType ('boolean' instead of 'string' at index 15) and gates a parameter on the wrong MinimumEngineVersion. Tooling that diffs the default table against a customised group reports spurious drift for the re-worded rows, and anything that enumerates the family to build a UI or a Terraform/CDK plan presents parameters the family does not define at those positions while omitting the ones it does.
Fix: the RDS engine-default cluster-parameter catalog — the static per-family parameter table that DescribeEngineDefaultClusterParameters projects into EngineDefaults.Parameters. The envelope, pagination members and element naming are already correct, so this is the catalog data and its ordering, not the operation's serializer.
Traces: rds-db-parameter-group-lifecycle-and-engine-defaults#task#11 (verdict mismatch, expected 200 / actual 200; diverging keys $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[11].ParameterName, [11].Description, [11].MinimumEngineVersion, [12].Description, [15].ParameterName, [15].Description, [15].DataType, [16].ParameterName, [16].Description, [16].SupportedEngineModes.member, [17].ParameterName, [17].Description, [18].Description, [19].Description).

## Evidence
Replay cluster index 37, service=rds, operation=DescribeEngineDefaultClusterParameters, verdict=mismatch, expected_status=200, actual_status=200, affected_count=1, owned_by=[] , stub_path="".
divergence_key: service=rds|DescribeEngineDefaultClusterParameters|status=200->200|keys=...EngineDefaults.Parameters.Parameter[11].Description,[11].MinimumEngineVersion,[11].ParameterName,[12].Description,[15].DataType,[15].Description,[15].ParameterName,[16].Description,[16].ParameterName,[16].SupportedEngineModes.member,[17].Description,[17].ParameterName,[18].Description,[19].Description

Expected (AWS recording) vs actual (emulator), per key:
- Parameter[11].ParameterName: expected 'aurora_read_replica_read_committed', got 'aurora_parallel_query'
- Parameter[11].Description: expected 'Enable support for ANSI SQL Read Committed isolation level on Aurora reader nodes', got 'Turns on parallel query for the DB cluster.'
- Parameter[11].MinimumEngineVersion: expected '5.7.mysql_aurora.2.07.0', got '5.7.mysql_aurora.2.09.0'
- Parameter[12].Description: expected 'IAM role ARN used to select data into AWS S3', got 'IAM role ARN used to select into AWS S3'
- Parameter[15].ParameterName: expected 'aws_default_comprehend_role', got 'autocommit'
- Parameter[15].Description: expected 'Default IAM role ARN used for integration with AWS Comprehend', got 'Sets the autocommit mode'
- Parameter[15].DataType: expected 'string', got 'boolean'
- Parameter[16].Description: expected 'Default IAM role ARN used to access AWS Lambda Service', got an IAM-role sentence of the emulator's own wording; Parameter[16].ParameterName and [16].SupportedEngineModes.member likewise diverge
- Parameter[17].ParameterName / [17].Description, [18].Description, [19].Description: diverge

Status and envelope shape are correct (HTTP 200, Query-protocol DescribeEngineDefaultClusterParametersResponse/Result/EngineDefaults/Parameters/Parameter nesting); only the row contents and their ordering diverge. No error code or error message is involved — AWS models no errors for this operation.

Model grounding: Smithy com.amazonaws.rds#AmazonRDSv19 DescribeEngineDefaultClusterParameters input DBParameterGroupFamily @required, output EngineDefaults, errors []; com.amazonaws.rds#Parameter members ParameterName/Description/DataType/MinimumEngineVersion/SupportedEngineModes as documented above.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus `simparity-wire-aws-v1`.
2. Replay fixture `rds-db-parameter-group-lifecycle-and-engine-defaults`, step `task#11` — the DescribeEngineDefaultClusterParameters call for the Aurora MySQL cluster parameter family exercised by that fixture.
3. Read the 200 response's $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter list and compare it element-by-element with the recorded response from index 11 onward.
4. Observe that Parameter[11] is named 'aurora_parallel_query' instead of 'aurora_read_replica_read_committed', Parameter[15] is 'autocommit' (DataType 'boolean') instead of 'aws_default_comprehend_role' (DataType 'string'), Parameter[12]'s description drops the word 'data' from AWS's 'IAM role ARN used to select data into AWS S3', and Parameter[16]-[19] diverge in ParameterName/Description/SupportedEngineModes. Every other step of the fixture passes, so the divergence is confined to the catalog rows this operation serves.
