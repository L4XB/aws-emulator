Issue-Source: trace-sweep-divergence
Issue-Trace: processing-job-script-output-and-delete
Issue-Step: teardown#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: processing-job-script-output-and-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: logs|DescribeLogStreams|2xx->4xx|$
Issue-Related: 20261209T095419Z-logs-answers-400-for-the-omics-workflow-log.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# CloudWatch Logs DescribeLogStreams refuses the SageMaker processing-job log group

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLogStreams

## Description
One net-new root cause under the `logs` service heading: the log group a SageMaker processing job writes to never exists, so DescribeLogStreams refuses with ResourceNotFoundException where AWS answers 200.

AWS:      Smithy (CloudWatch Logs): DescribeLogStreams takes logGroupName and models InvalidParameterException, ResourceNotFoundException and ServiceUnavailableException; ResourceNotFoundException means the named group does not exist. SageMaker creates /aws/sagemaker/ProcessingJobs on the caller's behalf when a processing job runs and writes a stream per container, so recorded AWS answers HTTP 200 with the job's streams (the fixture polls for that 200).
Emulator: HTTP 400 with {'__type': 'ResourceNotFoundException', 'message': 'The specified log group does not exist.'} for all 24 polling attempts — the group is never created, so no job log is retrievable.
Why:      job logs are the only way a client diagnoses a processing job; a client that tails or archives them gets a refusal that is indistinguishable from "you named the wrong group", and a teardown that waits for streams to appear blocks for its whole budget. The refusal is correctly shaped — the defect is that the group and its streams are never produced.
Fix:      the processing-job execution path must create the job's CloudWatch Logs group and a stream per container and emit the container output into it, so DescribeLogStreams resolves the group. (An existing open issue, 20261209T095419Z-logs-answers-400-for-the-omics-workflow-log.md, owns the same symptom for the Omics workflow log group and carries that fixture's replay key; this cluster is listed as neither already filed nor owned, and is the SageMaker processing-job group.)
Traces:   processing-job-script-output-and-delete#teardown#13.

## Evidence
processing-job-script-output-and-delete#teardown#13, DescribeLogStreams: status expected 200, got 400; poll: status 400, not the graded 200 after 24 attempts; body {'__type': 'ResourceNotFoundException', 'message': 'The specified log group does not exist.'}.

## Steps to Reproduce
1. CreateProcessingJob with a container entrypoint that prints to stdout; wait for ProcessingJobStatus=Completed.
2. DescribeLogStreams(logGroupName='/aws/sagemaker/ProcessingJobs') — expect HTTP 200 with a stream for the job (AWS creates the group as part of running the job). Observed: 400 ResourceNotFoundException 'The specified log group does not exist.'
