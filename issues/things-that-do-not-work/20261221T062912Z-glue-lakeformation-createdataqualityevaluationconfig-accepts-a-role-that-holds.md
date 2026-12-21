Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table
Issue-Key: glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table|_refused#24|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# glue__lakeformation: CreateDataQualityEvaluationConfig accepts a role that holds no Lake Formation DESCRIBE on the target table

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataQualityEvaluationConfig

## Description
Cause 1 of 1 — CreateDataQualityEvaluationConfig performs no Lake Formation permission check on the table its DataSource names.
  AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) — CreateDataQualityEvaluationConfig models AccessDeniedException (client, HTTP 400) alongside InvalidInputException and EntityNotFoundException; DataSource (DataQualityEvaluationConfigDataSource) and Role (RoleString) are @required. The authorization rule itself is recorded behavior only (documented at https://docs.aws.amazon.com/glue/latest/dg/data-quality-catalog-monitoring-getting-started.html): when Lake Formation decides access to the table (the table carries no IAM_ALLOWED_PRINCIPALS grant), the configuration's Role must hold the Lake Formation DESCRIBE permission on the table named by DataSource.GlueTables, and a request whose Role does not is refused with HTTP 400 AccessDeniedException and the message 'Data quality evaluation configuration role <roleArn> does not have the Lake Formation DESCRIBE permission on the table <databaseName>.<tableName>: Insufficient Lake Formation permission(s): Required Describe on <tableName>'. Fixed text: 'Data quality evaluation configuration role ' / ' does not have the Lake Formation DESCRIBE permission on the table ' / ': Insufficient Lake Formation permission(s): Required Describe on '; variable parts: the request's Role ARN, and the database and table names from DataSource.GlueTables (the bare table name repeats at the end). Nothing is created — a following GetDataQualityEvaluationConfig on that name is refused EntityNotFoundException. The same request succeeds for a table the role does hold DESCRIBE on, and succeeds for the refused table once DESCRIBE is granted.
  Emulator: the create is accepted with HTTP 200, answering {'Name': <name>, 'EvaluationRunMode': 'EVALUATION_CONFIG'}, for a role holding no Lake Formation grant whatsoever on the target table; the configuration is stored and readable.
  Why: this is an authorization bypass. A client verifying that a data-quality configuration cannot be pointed at a table its evaluation role may not describe sees the opposite of AWS's answer, its AccessDeniedException handling never runs, and a configuration AWS would refuse is created and scheduled against a table the role cannot read — so the deny-then-grant workflow (grant DESCRIBE, retry) is untestable because the pre-grant request already succeeded.
  Fix: the Lake Formation precondition check in CreateDataQualityEvaluationConfig's handler in the glue service crate — before writing state, resolve the Lake Formation permissions the request's Role holds on DataSource.GlueTables's table and answer AccessDeniedException (400) with AWS's sentence when DESCRIBE is absent and the table is not IAM_ALLOWED_PRINCIPALS-granted.
  Traces: glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table.

Related but not covering: open issue 20261216T225108Z-glue-lakeformation-lake-formation-grants-are-not-enforced-in-glue.md reports Lake Formation grants being ignored in SearchTables, data-cells filters and CreateCrawler. It does not carry this check's replay key and names no data-quality operation, so this cause is net-new; a fixer should expect a shared Lake Formation permission-resolution helper to serve both.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (bootstrap_signal false). Verdict 'mismatch' under service heading '### glue__lakeformation'; the suite marked it neither ALREADY FILED nor OWNED.

glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table — AssertionError: "the call was expected to be refused but returned {'Name': 'sim2real-xsvc-dqlf-69d416fb9392', 'EvaluationRunMode': 'EVALUATION_CONFIG', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}". The check first asserts the target table carries no IAM_ALLOWED_PRINCIPALS grant (so Lake Formation decides access), grants the new role DESCRIBE on a sibling table 'granted' only, confirms the control create on 'granted' is accepted, and then creates the same configuration against table 'withheld'. Expected: ('AccessDeniedException', 'Data quality evaluation configuration role <roleArn> does not have the Lake Formation DESCRIBE permission on the table <db>.withheld: Insufficient Lake Formation permission(s): Required Describe on withheld'). Got: HTTP 200 with the configuration created. The generated name, role ARN and database name in the output are this run's values filling the message template, not requirements.

Model consulted: smithy_query query=operation operation=CreateDataQualityEvaluationConfig on services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json — errors AccessDeniedException, AlreadyExistsException, EntityNotFoundException, IdempotentParameterMismatchException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (all client, HTTP 400) plus InternalServiceException (server, 500); Name, Level, DataSource and Role are @required.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a Glue database with CreateTableDefaultPermissions=[] (so its tables carry no IAM_ALLOWED_PRINCIPALS grant) and two EXTERNAL_TABLE tables in it, 'granted' and 'withheld'.
3. Create an IAM role trusting glue.amazonaws.com with glue:GetDatabase/GetTable/GetTables/GetPartitions and lakeformation:GetDataAccess.
4. lakeformation.grant_permissions(Principal={'DataLakePrincipalIdentifier': <roleArn>}, Resource={'Table': {'DatabaseName': <db>, 'Name': 'granted'}}, Permissions=['DESCRIBE']) — grant DESCRIBE on 'granted' only.
5. Control: glue.create_data_quality_evaluation_config(Name=C, Level='TABLE', Role=<roleArn>, Triggers=['SCHEDULE'], ScheduleExpression='cron(0 0 1 1 ? *)', DataSource={'GlueTables': {'DatabaseName': <db>, 'TableNamePattern': 'granted'}}) — accepted on AWS and on the emulator.
6. The divergence: the same call with TableNamePattern='withheld'. AWS answers HTTP 400 AccessDeniedException with 'Data quality evaluation configuration role <roleArn> does not have the Lake Formation DESCRIBE permission on the table <db>.withheld: Insufficient Lake Formation permission(s): Required Describe on withheld' and creates nothing (GetDataQualityEvaluationConfig on that name is then EntityNotFoundException). The emulator answers HTTP 200 and stores the configuration.
7. Equivalent replay: run the behavioral suite and inspect the check in trace_ids.
