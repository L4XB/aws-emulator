Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-job-schema-version-describe-relations
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-job-schema-version-describe-relations sagemaker-list-cluster-nodes-unknown-cluster-refusals sagemaker-pipeline-executions-listed-by-version-alias sagemaker-tuning-job-stop-and-describe studio-domain-user-presigned-url-lifecycle training-job-delete-after-stop
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeJobSchemaVersion|4xx->4xx|$.Message
Issue-Key: sagemaker|ListClusterNodes|4xx->4xx|$.Message
Issue-Key: sagemaker|ListPipelineExecutions|4xx->4xx|$.Message
Issue-Key: sagemaker|StopHyperParameterTuningJob|4xx->4xx|$.message
Issue-Key: sagemaker|CreatePresignedDomainUrl|4xx->4xx|$.Message
Issue-Key: sagemaker|DeleteTrainingJob|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker describe, list, stop and delete refusals use emulator wording instead of AWS's

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobSchemaVersion

## Description
Six independent net-new root causes under the `sagemaker` service heading, all on read/stop/delete paths: the refusal carries the right HTTP status and the right error code but the emulator's own message text. This issue bundles SIX causes (Cause 1 of 6 ... Cause 6 of 6) and ALL SIX must be closed before submitting.

Cause 1 of 6: DescribeJobSchemaVersion's not-found refusal.
AWS:      Smithy: DescribeJobSchemaVersion is addressed by job category plus schema version and models ResourceNotFound (HTTP 400); the sentence is recorded behavior only. Recorded: HTTP 400, `Message` = `Schema version <SchemaVersion> not found for job category <JobCategory>`. Fixed text: `Schema version `, ` not found for job category `; the variable parts are the schema version and the job category from the request.
Emulator: same status/code, message `Could not find job config schema version "<SchemaVersion>".` — the job category, which is half of the resource's identity, is dropped.
Why:      a caller probing several categories for a version cannot tell from the message which (category, version) pair was missing, and a client matching AWS's sentence does not recognise the refusal.
Fix:      DescribeJobSchemaVersion's handler validation — emit AWS's sentence naming both the requested version and the job category.
Traces:   sagemaker-job-schema-version-describe-relations#task#4.

Cause 2 of 6: ListClusterNodes's unknown-cluster refusal prefixes the error code into the message.
AWS:      Smithy: ListClusterNodes takes ClusterName and models ResourceNotFound (HTTP 400). Recorded: HTTP 400, `Message` = `Specified cluster not found` — entirely fixed text, no variable part, and the error code travels in the `__type`/error-code field, never inside the message.
Emulator: `Message` = `ClusterNotExistsException: Specified cluster not found` — the exception name is concatenated into the human-readable message.
Why:      any client that logs or string-matches the message sees a code that AWS never puts there; worse, the leaked name (`ClusterNotExistsException`) is not the modeled error shape, so operators debugging against AWS documentation chase a shape that does not exist.
Fix:      ListClusterNodes's handler (and the shared refusal builder it uses) must put the error code only in the error-code field and leave the message as AWS's fixed sentence.
Traces:   sagemaker-list-cluster-nodes-unknown-cluster-refusals#task#2.

Cause 3 of 6: ListPipelineExecutions's unknown-alias refusal.
AWS:      Smithy: ListPipelineExecutions accepts PipelineVersionAlias (@length 1..128) and models ResourceNotFound (HTTP 400); the sentence is recorded behavior only. Recorded: HTTP 400, `Message` = `Alias '<PipelineVersionAlias>' not found for pipeline <pipeline ARN>`. Fixed text: `Alias '`, `' not found for pipeline `; variable parts: the alias from the request and the pipeline's ARN.
Emulator: `Pipeline <pipeline ARN> does not have a version with alias <alias>.` — the alias is not single-quoted and the clause order is inverted.
Why:      a client that distinguishes "no such alias" from "no such pipeline" by matching the leading `Alias '...' not found` clause cannot, so an alias-driven deploy gate treats a missing alias as a missing pipeline.
Fix:      ListPipelineExecutions's alias resolution — emit AWS's sentence with the alias single-quoted and the pipeline ARN trailing.
Traces:   sagemaker-pipeline-executions-listed-by-version-alias#task#10.

Cause 4 of 6: StopHyperParameterTuningJob's refusal for a job already stopped or terminal.
AWS:      Smithy: StopHyperParameterTuningJob takes HyperParameterTuningJobName and models ResourceNotFound (HTTP 400); the sentence is recorded behavior only. Recorded: HTTP 400, `message` = `You can't stop the <HyperParameterTuningJobName> tuning job because it is being stopped or is already in a terminal state.` Fixed text: `You can't stop the `, ` tuning job because it is being stopped or is already in a terminal state.`; the variable part is the job name from the request. Note AWS deliberately covers "being stopped" and "already terminal" with ONE sentence and does not name the current status.
Emulator: `The hyperparameter tuning job "<name>" is Stopped and is not running, so there is nothing to stop.` — a different sentence that also leaks the current status.
Why:      a client that stops jobs idempotently matches AWS's sentence to swallow the refusal; it does not match here, so cleanup code aborts on a job that is already stopped.
Fix:      StopHyperParameterTuningJob's handler validation — emit AWS's single sentence for both the stopping and the terminal case.
Traces:   sagemaker-tuning-job-stop-and-describe#task#9.

Cause 5 of 6: CreatePresignedDomainUrl's missing-user-profile refusal appends a period AWS does not emit.
AWS:      Smithy: CreatePresignedDomainUrl requires DomainId and UserProfileName and models ResourceNotFound (HTTP 400). Recorded: HTTP 400, `Message` = `UserProfile [<user-profile ARN>] does not exist` — fixed text `UserProfile [` and `] does not exist` with NO trailing period; the variable part is the user-profile ARN derived from the request's DomainId and UserProfileName.
Emulator: the same sentence with a trailing `.` appended: `UserProfile [<arn>] does not exist.`
Why:      an exact-match assertion or a log-scraping alert tuned on AWS's text fails on the extra character; the emulator's message is otherwise byte-identical, so this is purely a wording defect in the terminator.
Fix:      CreatePresignedDomainUrl's handler (and whatever shared `<resource> does not exist` builder it calls) must not append a period to this sentence.
Traces:   studio-domain-user-presigned-url-lifecycle#task#9.

Cause 6 of 6: DeleteTrainingJob's non-terminal-state refusal.
AWS:      Smithy: DeleteTrainingJob takes TrainingJobName and models ResourceNotFound (HTTP 400); the sentence is recorded behavior only. Recorded: HTTP 400, `Message` = `A training job must be in a terminal state to be deleted. Job with name <TrainingJobName> and account <account id> is in <TrainingJobStatus> status.` Fixed text: `A training job must be in a terminal state to be deleted. Job with name `, ` and account `, ` is in `, ` status.`; variable parts: the job name from the request, the caller's account id, and the job's current status from state.
Emulator: `Unable to delete training job <name> because it is in the <status> state. You can delete only training jobs that are in a terminal state (Stopped, Failed, or Completed) and don't retain an Available managed warm pool.` — a different sentence that omits the account id.
Why:      a client that waits for a terminal state before deleting keys off AWS's leading clause; it does not match, so the wait-then-delete loop treats the refusal as fatal.
Fix:      DeleteTrainingJob's handler validation — emit AWS's sentence with the job name, the account id and the current status.
Traces:   training-job-delete-after-stop#task#6.

## Evidence
All six steps replayed with the expected status and error code; only the message diverged.

Cause 1 — sagemaker-job-schema-version-describe-relations#task#4, DescribeJobSchemaVersion, 400 vs 400:
  $.Message expected 'Schema version 987.654.321 not found for job category AgentRFT'
  got 'Could not find job config schema version "987.654.321".'

Cause 2 — sagemaker-list-cluster-nodes-unknown-cluster-refusals#task#2, ListClusterNodes, 400 vs 400:
  $.Message expected 'Specified cluster not found'
  got 'ClusterNotExistsException: Specified cluster not found'

Cause 3 — sagemaker-pipeline-executions-listed-by-version-alias#task#10, ListPipelineExecutions, 400 vs 400:
  $.Message expected "Alias 'retired' not found for pipeline arn:aws:sagemaker:<region>:<account>:pipeline/<pipeline>"
  got 'Pipeline arn:aws:sagemaker:<region>:<account>:pipeline/<pipeline> does not have a version with alias retired.'

Cause 4 — sagemaker-tuning-job-stop-and-describe#task#9, StopHyperParameterTuningJob, 400 vs 400:
  $.message expected "You can't stop the <job name> tuning job because it is being stopped or is already in a terminal state."
  got 'The hyperparameter tuning job "<job name>" is Stopped and is not running, so there is nothing to stop.'

Cause 5 — studio-domain-user-presigned-url-lifecycle#task#9, CreatePresignedDomainUrl, 400 vs 400:
  $.Message expected 'UserProfile [arn:aws:sagemaker:<region>:<account>:user-profile/<domain>/<profile>] does not exist'
  got the identical sentence with a trailing '.' appended

Cause 6 — training-job-delete-after-stop#task#6, DeleteTrainingJob, 400 vs 400:
  $.Message expected 'A training job must be in a terminal state to be deleted. Job with name <name> and account <account> is in InProgress status.'
  got "Unable to delete training job <name> because it is in the InProgress state. You can delete only training jobs that are in a terminal state (Stopped, Failed, or Completed) and don't retain an Available managed warm pool."

## Steps to Reproduce
Cause 1: DescribeJobSchemaVersion for job category 'AgentRFT' and SchemaVersion '987.654.321'; expect 'Schema version 987.654.321 not found for job category AgentRFT'.
Cause 2: ListClusterNodes(ClusterName=<never created>); expect Message exactly 'Specified cluster not found' with the code only in the error-code field.
Cause 3: CreatePipeline, create a version, then ListPipelineExecutions(PipelineName=P, PipelineVersionAlias='retired') for an alias that was never set; expect "Alias 'retired' not found for pipeline <arn>".
Cause 4: CreateHyperParameterTuningJob, StopHyperParameterTuningJob, wait for Stopped, then StopHyperParameterTuningJob again; expect "You can't stop the <name> tuning job because it is being stopped or is already in a terminal state."
Cause 5: CreateDomain, then CreatePresignedDomainUrl(DomainId=D, UserProfileName=<never created>); expect 'UserProfile [<arn>] does not exist' with no trailing period.
Cause 6: CreateTrainingJob, then DeleteTrainingJob while the job is InProgress; expect 'A training job must be in a terminal state to be deleted. Job with name <name> and account <account> is in InProgress status.'
