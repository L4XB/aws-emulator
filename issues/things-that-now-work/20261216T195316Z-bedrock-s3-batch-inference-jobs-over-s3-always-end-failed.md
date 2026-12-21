Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__s3.batch-inference-input-key-s3-stores-with-equals-sign-rejected bedrock__s3.batch-inference-reads-only-the-object-its-input-uri-names bedrock__s3.batch-inference-writes-results-under-job-id-in-output-uri bedrock__s3.evaluation-job-reads-custom-dataset-through-folder-scoped-role
Issue-Key: bedrock__s3.batch-inference-input-key-s3-stores-with-equals-sign-rejected|run#36|AssertionError|assert done["status"] == "Completed", (
Issue-Key: bedrock__s3.batch-inference-reads-only-the-object-its-input-uri-names|run#13|AssertionError|assert job["status"] == "Completed", (
Issue-Key: bedrock__s3.batch-inference-writes-results-under-job-id-in-output-uri|run#13|AssertionError|assert job["status"] == "Completed", f"job ended {job['status']!r}: {job.get('message')!r}"
Issue-Key: bedrock__s3.evaluation-job-reads-custom-dataset-through-folder-scoped-role|run#25|AssertionError|assert records, f"expected a scored-records .jsonl under scores/, got {keys!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.s3#AmazonS3
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Batch inference jobs over S3 always end Failed, and evaluation output objects are misnamed (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateModelInvocationJob

## Description
Two net-new root causes where Bedrock jobs read and write S3. Both must be closed before submitting.

Cause 1 of 2: every batch inference job ends Failed because the runtime serves no inference.
AWS: a CreateModelInvocationJob whose s3InputDataConfig URI names a readable JSONL object and whose s3OutputDataConfig URI names a writable prefix runs to status Completed; it reads ONLY the object its input URI names (sibling objects under the same prefix are untouched) and writes its results under <outputPrefix>/<jobId>/. Input keys containing an '=' are refused per the recorded key rules rather than failing the job.
Emulator: the job reaches 'Failed' with the failure message "No model runs in this Amazon Bedrock Runtime emulator, so it serves no embedding inference for <modelId>." for every one of those shapes, so neither the output layout nor the input-selection behaviour is ever produced.
Why: a client cannot complete a single batch inference job, so no result object is written and anything downstream (output parsing, per-job prefixes, key validation) is unreachable; Failed with an emulator-authored message is also not an AWS failure a client could handle.
Fix: the model-invocation-job execution stage - it must perform the per-record inference (served by the Bedrock Runtime emulator's embedding/invoke path) and write the result objects.
Traces: bedrock__s3.batch-inference-input-key-s3-stores-with-equals-sign-rejected, bedrock__s3.batch-inference-reads-only-the-object-its-input-uri-names, bedrock__s3.batch-inference-writes-results-under-job-id-in-output-uri

Cause 2 of 2: the evaluation job's scored-records object is not named *_output.jsonl.
AWS: an automated evaluation job writes its scored records to <outputPrefix>/<jobName>/<jobId>/models/<modelId>/taskTypes/<taskType>/datasets/<datasetName>/<id>_output.jsonl - the object name carries a per-run id followed by "_output.jsonl" (the id and all path segments are run values; the "_output.jsonl" suffix is the requirement), one JSON record per dataset line.
Emulator: the only object under the output prefix is .../datasets/<datasetName>/output.jsonl - the name lacks the "<id>_" prefix, so a client globbing for *_output.jsonl finds nothing.
Why: consumers of evaluation results select the scored-records object by that suffix; with a bare output.jsonl they either read nothing or must special-case the emulator.
Fix: the evaluation-job result writer's output object naming.
Traces: bedrock__s3.evaluation-job-reads-custom-dataset-through-folder-scoped-role

## Evidence
Cause 1: "expected the accepted job to finish Completed, got 'Failed': 'No model runs in this Amazon Bedrock Runtime emulator, so it serves no embedding inference for amazon.titan-embed-text-v2:0.'" (also "expected the job to finish Completed, got 'Failed': ..." and "job ended 'Failed': ...").
Cause 2: "expected a scored-records .jsonl under scores/, got ['scores/sim2real-xsvc-evds-<id>/<jobId>/models/amazon.nova-lite-v1:0/taskTypes/QuestionAndAnswer/datasets/basics/output.jsonl']" - the check selects keys ending in '_output.jsonl'.

## Steps to Reproduce
Cause 1: put a records.jsonl under s3://<bucket>/in/, CreateModelInvocationJob with s3InputDataConfig s3Uri=s3://<bucket>/in/records.jsonl and s3OutputDataConfig s3Uri=s3://<bucket>/results/, then poll GetModelInvocationJob to a terminal status and list the output prefix.
Cause 2: put a questions JSONL under s3://<bucket>/questions/, CreateEvaluationJob (automated, QuestionAndAnswer) with outputDataConfig s3Uri=s3://<bucket>/scores/, wait for Completed, then ListObjectsV2 under scores/ and look for a key ending in _output.jsonl.
