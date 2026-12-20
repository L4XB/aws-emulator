Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials
Issue-Key: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials|run#37|AssertionError|assert [a["name"] for a in outputs] == ["Hashed"], f"output artifacts {outputs!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 66a367420264e2536343cc1f93cd411477bf75cb

# codepipeline__lambda__s3: a succeeded Lambda invoke action records no output artifacts, so ListActionExecutions reports output.outputArtifacts as an empty list

> _Note: this issue was identified against the code base at commit `66a367420264e2536343cc1f93cd411477bf75cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionExecutions

## Description
One net-new root cause in CodePipeline's action-execution history, grounded in the behavioral check codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials. The emulator now gets most of this scenario right — the pipeline execution reaches Succeeded, the Hash action is recorded exactly once, its output.outputVariables carry the digest the function published, and its input.inputArtifacts correctly name 'Raw' in the artifact store — and then serves an EMPTY output.outputArtifacts list for an action that declared one.

Cause 1 of 1: ListActionExecutions serves output.outputArtifacts = [] for a Succeeded Invoke/Lambda action whose declaration carries an outputArtifacts entry.

AWS: Smithy (com.amazonaws.codepipeline#CodePipeline_20150709): ListActionExecutions -> actionExecutionDetails: ActionExecutionDetailList of ActionExecutionDetail, whose `output` member targets ActionExecutionOutput {outputArtifacts: ArtifactDetailList, executionResult: ActionExecutionResult, outputVariables: OutputVariablesMap}. ArtifactDetail = {name: ArtifactName @length(min 1, max 100) @pattern ^[a-zA-Z0-9_\-]+$ — documented as "The artifact object name for the action execution"; s3location: S3Location{bucket, key}}. When a pipeline stage declares an action with outputArtifacts [{name: <N>}] and that action reaches Succeeded, AWS records one ArtifactDetail per declared output artifact: name = the declared artifact name taken from the pipeline declaration, and s3location.bucket = the pipeline's artifactStore location with s3location.key = the artifact object key the pipeline allocated for that artifact in that execution. The requirement is one entry per declared output artifact, named after the declaration and located in the artifact store; the concrete bucket name, key, pipeline name and digest in any one run are values from the request and the emulator's own state, never part of the template.

Emulator: the Hash action's record is served with `output` present and populated for outputVariables ({'digest': <sha256 of salt+payload>}, which matches), but output.outputArtifacts is the empty list even though the Derive stage's action declares outputArtifacts [{"name": "Hashed"}] and the job worker wrote the object to the location CodePipeline handed it in the job's data.outputArtifacts[0].location.s3Location. The replay reports: AssertionError: output artifacts []  (assertion `[a["name"] for a in outputs] == ["Hashed"]`). HTTP status matches (200 expected, 200 served); the input side of the same record is correct, so this is specifically the output-artifact projection and not the whole record.

Why: output.outputArtifacts is the only handle a client has for locating what an action produced — a downstream stage resolves its inputArtifacts from the upstream action's recorded output artifacts, and an operator or artifact-consuming tool fetches the produced object out of the artifact bucket by that s3location. With an empty list, a run that produced an artifact is indistinguishable from one that produced none: any consumer chaining a stage off a Lambda invoke action's output, or reading back the derived bytes, resolves nothing even though the action and the execution both report Succeeded.

Fix: the ActionExecutionDetail output projection behind the ListActionExecutions handler, and the action-execution record the Invoke/Lambda action writes when it completes — the artifact entries the pipeline allocated for the action's declared outputArtifacts (the same locations it already hands the job worker in GetJobDetails' data.outputArtifacts) must be recorded onto the action-execution's output and serialized, not dropped.

Related but NOT covering this cause: 20261220T025243Z-codepipeline-execution-detail-records-drop-modeled-output-members.md covers (a) the `output` member being omitted entirely for a non-terminal Manual approval, (b) a Succeeded S3 *source* action's executionResult/outputVariables record, and (c) the shape of s3location.key — here `output` IS served, outputVariables ARE correct, and the action is an Invoke/Lambda action, so no s3location is reached at all. Also not covering: 20261216T210933Z-codepipeline-lambda-s3-getjobdetails-hands-the-lambda-job.md (GetJobDetails artifactCredentials — the worker in this check now obtains those credentials and completes its S3 work successfully) and 20261216T210933Z-codepipeline-lambda-4-causes-a-lambda-invoke-action.md (declaration-time validation of Lambda invoke actions).

Traces: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials.

## Evidence
Behavioral check codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials, verdict [mismatch]:

  File "check_codepipeline__lambda__s3_lambda_invoke_action_writes_a_derived_output_artifact_with_the_job_credentials.py", line 263, in run
    assert [a["name"] for a in outputs] == ["Hashed"], f"output artifacts {outputs!r}"
  AssertionError: output artifacts []

Everything the check asserts before that point passed against the emulator:
- GetPipelineExecution reached a terminal pipelineExecution.status of 'Succeeded'.
- ListActionExecutions(pipelineName, filter={pipelineExecutionId}) returned exactly one actionExecutionDetails element with actionName 'Hash'.
- That element's output.outputVariables == {'digest': sha256(<UserParameters salt> + <payload>)} — i.e. the Lambda job worker ran, read its input artifact through the job's artifactCredentials, wrote its output object, and PutJobSuccessResult's outputVariables were recorded.
- That element's input.inputArtifacts == [{'name': 'Raw', ...}] with input.inputArtifacts[0].s3location.bucket == the pipeline's artifactStore bucket.

Expected (AWS): output.outputArtifacts == [ {name: 'Hashed', s3location: {bucket: <the pipeline's artifactStore location>, key: <the artifact object key allocated for 'Hashed' in this execution>}} ] — one ArtifactDetail per declared output artifact, named from the pipeline declaration.
Actual (emulator): output.outputArtifacts == [] .

Pipeline declaration under test (Derive stage):
  {"name": "Hash", "runOrder": 1,
   "actionTypeId": {"category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"},
   "configuration": {"FunctionName": <fn>, "UserParameters": <salt>},
   "inputArtifacts": [{"name": "Raw"}],
   "outputArtifacts": [{"name": "Hashed"}]}

Because outputArtifacts is empty the check cannot reach its terminal read (GetObject of outputs[0].s3location and unzip of digest.txt), so the artifact bytes themselves are unverified by this run.

Names, bucket names, the salt, the payload and the digest differ in every run and are not part of the requirement; the requirement is the presence of one entry named after the declared output artifact, in the artifact store.

## Steps to Reproduce
1. Create a versioned source bucket and put in.zip (a zip holding payload.txt) into it; create a second, unversioned bucket to serve as the pipeline's artifactStore.
2. Create a Lambda function (python3.13) whose role may only call codepipeline:PutJobSuccessResult / PutJobFailureResult. The handler reads event['CodePipeline.job']['data']['artifactCredentials'], GETs data.inputArtifacts[0].location.s3Location, derives a value, PUTs a zip to data.outputArtifacts[0].location.s3Location, and calls PutJobSuccessResult with outputVariables.
3. Create a pipeline whose Source stage is an S3 source action producing outputArtifacts [{"name":"Raw"}] and whose Derive stage is an action with actionTypeId {category: Invoke, owner: AWS, provider: Lambda, version: "1"}, configuration {FunctionName, UserParameters}, inputArtifacts [{"name":"Raw"}] and outputArtifacts [{"name":"Hashed"}].
4. Wait for the execution CreatePipeline starts to reach a terminal status (it reaches 'Succeeded' on the emulator).
5. Call ListActionExecutions(pipelineName=<name>, filter={"pipelineExecutionId": <that execution>}) and read the element whose actionName is 'Hash'.
6. Inspect $.output.outputArtifacts: AWS serves one ArtifactDetail {name: 'Hashed', s3location: {bucket: <artifactStore bucket>, key: <allocated artifact key>}}; the emulator serves []. $.output.outputVariables and $.input.inputArtifacts in the same element are already correct, so compare only the outputArtifacts member.
7. Confirm the object really was produced: fetch the key the job handed the worker in data.outputArtifacts[0].location.s3Location out of the artifact bucket — the derived zip is there, it is simply not recorded onto the action execution. Do NOT compare the generated actionExecutionId, timestamps, bucket names or the digest value.
