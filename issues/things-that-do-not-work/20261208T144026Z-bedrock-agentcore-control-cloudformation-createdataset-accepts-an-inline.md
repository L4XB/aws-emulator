Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__cloudformation.deploy-dataset-missing-turns-field-rejected
Issue-Key: bedrock-agentcore-control__cloudformation.deploy-dataset-missing-turns-field-rejected|run#12|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Commit: 254129b526d08acaa9d51ba30352be317a213fb8

# bedrock-agentcore-control + cloudformation: CreateDataset accepts an inline example missing the required 'turns' field, so AWS::BedrockAgentCore::Dataset reaches CREATE_COMPLETE instead of rolling the stack back

> _Note: this issue was identified against the code base at commit `254129b526d08acaa9d51ba30352be317a213fb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataset

## Description
Cause 1 of 1: CreateDataset performs no schema validation of the inline dataset examples against the dataset's declared schemaType, so a malformed example is stored instead of refused — and the CloudFormation AWS::BedrockAgentCore::Dataset handler therefore succeeds on a template AWS refuses.
Failing check ids: bedrock-agentcore-control__cloudformation.deploy-dataset-missing-turns-field-rejected

AWS: CreateDataset (POST /datasets, success code 202) models errors AccessDeniedException(403), ConflictException(409), InternalServerException(500), ServiceQuotaExceededException(402), ThrottlingException(429) and ValidationException(400) — Smithy: CreateDataset errors include ValidationException @httpError 400 with required members `message` and `reason` (ValidationExceptionReason). `source` is the DataSourceType union; `source.inlineExamples.examples` is a required DatasetExampleList whose member is the free-form document shape SensitiveJson, so the per-example field requirements are NOT expressible in the model and are enforced by the service against `schemaType` (Smithy: DatasetSchemaType enum = AGENTCORE_EVALUATION_PREDEFINED_V1 | AGENTCORE_EVALUATION_SIMULATED_V1 | THIRD_PARTY_EVALUATION_V1). Recorded behavior only for the rule itself: with schemaType AGENTCORE_EVALUATION_PREDEFINED_V1, an example object that omits `turns` is refused with HTTP 400, error code ValidationException. Through CloudFormation the resource goes CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE, and the resource's ResourceStatusReason is a registry-handler reason of the form:
  Resource handler returned message: "Example at index <i> failed schema validation: Required field '<field>' is missing from example content (Service: AgentCoreEvaluationControlPlane; Operation: CreateDataset; Status Code: 400; Error Code: ValidationException; Request ID: <id>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)
Fixed text of that message: "Example at index " ... " failed schema validation: Required field '" ... "' is missing from example content", then the parenthesised service-exception suffix "(Service: AgentCoreEvaluationControlPlane; Operation: CreateDataset; Status Code: 400; Error Code: ValidationException; Request ID: <id>)". Variable parts: <i> is the zero-based position of the offending entry in source.inlineExamples.examples as sent in the request; <field> is the schema field absent from that entry (here `turns`); <id>/<token> are per-run values and are not part of the requirement. HandlerErrorCode is InvalidRequest.

Emulator: the same template with the example's `turns` present creates the dataset and the stack reaches CREATE_COMPLETE (positive control passes, and ListDatasets returns the created dataset matching the stack's DatasetId/DatasetArn outputs). The template whose single inline example is {"scenario_id": "..."} with no `turns` is ALSO accepted: CreateDataset returns success, the Dataset resource reaches CREATE_COMPLETE and the stack ends CREATE_COMPLETE. The replay fails at `assert status == "ROLLBACK_COMPLETE"` with `AssertionError: rejected stack ended 'CREATE_COMPLETE'`. No ValidationException is raised, no CREATE_FAILED event with the handler reason above is emitted, and a dataset by the rejected name is left listed in state.

Why: a client relying on AWS's behavior treats stack outcome as the verdict on its dataset definition. Here a dataset whose examples do not satisfy the declared schema is reported as provisioned, so the malformed dataset silently enters state and is listed by ListDatasets; any later evaluation built on it fails at a point far from the cause instead of at CreateDataset. Negative-path tests and CloudFormation rollback logic that expect ROLLBACK_COMPLETE plus an InvalidRequest handler reason never fire, and infrastructure-as-code pipelines promote a broken dataset as a successful deployment.

Fix: belongs in the CreateDataset handler's input validation for the bedrock-agentcore-control service — the per-example schema check of source.inlineExamples.examples against the request's schemaType must run before the dataset is admitted to state, and must surface as a 400 ValidationException (reason FieldValidationFailed) with the message wording above. The CloudFormation AWS::BedrockAgentCore::Dataset resource handler must then map that refusal to CREATE_FAILED with HandlerErrorCode InvalidRequest and let the stack roll back, leaving no dataset in state.

Traces: bedrock-agentcore-control__cloudformation.deploy-dataset-missing-turns-field-rejected (mismatch; assertion at check line 230: `assert status == "ROLLBACK_COMPLETE"`). Related but distinct open issues that do NOT cover this one: 20261207T044831Z-bedrock-agentcore-control-the-three-dataset-list-operations.md (dataset LIST operations not dispatched) and 20261206T063012Z-bedrock-agentcore-control-cloudformation-ref-and-fn-getatt.md (Evaluator Ref/GetAtt identity).

## Evidence
Expected (AWS): CreateDataset with schemaType=AGENTCORE_EVALUATION_PREDEFINED_V1 and source.inlineExamples.examples=[{"scenario_id": "..."}] (no `turns`) -> HTTP 400, Error Code ValidationException. Via CloudFormation the Dataset resource goes CREATE_FAILED and the stack ends ROLLBACK_COMPLETE, with the resource reason (masked for per-run ids) exactly:
  message = "Example at index 0 failed schema validation: Required field 'turns' is missing from example content (Service: AgentCoreEvaluationControlPlane; Operation: CreateDataset; Status Code: 400; Error Code: ValidationException; Request ID: <id>)"
  HandlerErrorCode = "InvalidRequest"
and ListDatasets lists no dataset by that datasetName.

Actual (emulator): CreateDataset returns success for the same input; the Dataset resource reaches CREATE_COMPLETE and the stack's terminal status is CREATE_COMPLETE. Replay output:
  File "check_bedrock_agentcore_control__cloudformation_deploy_dataset_missing_turns_field_rejected.py", line 230, in run
    assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
  AssertionError: rejected stack ended 'CREATE_COMPLETE'
No CREATE_FAILED event and no ValidationException are produced, so the expected handler reason/HandlerErrorCode pair is never emitted. The positive control in the same check (identical template WITH `turns`) passed, so the divergence is confined to the missing validation, not to dataset creation generally.

Model citation: Smithy CreateDataset — http POST /datasets code 202; errors include ValidationException (errorKind client, httpError 400, required members message + reason:ValidationExceptionReason, optional fieldList); input.source -> DataSourceType union {inlineExamples: InlineExamplesSource, s3Source: S3Source}; InlineExamplesSource.examples required, DatasetExampleList length 1..1000 of SensitiveJson (document) — hence the per-example `turns` requirement is service-enforced, recorded behavior only.

## Steps to Reproduce
1. Boot the emulator and replay bedrock-agentcore-control__cloudformation.deploy-dataset-missing-turns-field-rejected.
2. Positive control: CreateStack with a template containing one resource of Type AWS::BedrockAgentCore::Dataset with Properties {DatasetName: <alnum name>, SchemaType: "AGENTCORE_EVALUATION_PREDEFINED_V1", Source: {InlineExamples: {Examples: [{"scenario_id": "sim2real-scenario-1", "turns": [{"role": "user", "input": "hello", "content": "hello"}]}]}}} and Outputs DatasetArn={Ref: Dataset}, DatasetId={Fn::GetAtt: [Dataset, DatasetId]}. Poll DescribeStacks by StackId -> CREATE_COMPLETE, and ListDatasets lists it. (This part already passes.)
3. CreateStack a second stack with the SAME template except the single inline example omits the "turns" key: Examples: [{"scenario_id": "sim2real-scenario-1"}].
4. Poll DescribeStacks by StackId until terminal. Observed: CREATE_COMPLETE. Expected: ROLLBACK_COMPLETE.
5. DescribeStackEvents for that stack and read the Dataset resource's CREATE_FAILED ResourceStatusReason. Expected the handler reason quoted in the evidence with HandlerErrorCode InvalidRequest; observed no CREATE_FAILED event at all.
6. Call ListDatasets (paginated) and filter by the bad datasetName. Expected []; observed the dataset present.
