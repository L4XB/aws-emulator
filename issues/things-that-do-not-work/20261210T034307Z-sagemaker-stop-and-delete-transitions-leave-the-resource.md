Issue-Source: trace-sweep-divergence
Issue-Trace: automl-v2-tabular-job-create-stop-describe
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automl-v2-tabular-job-create-stop-describe notebook-instance-stop-update-start-lifecycle processing-job-delete-after-completion processing-job-script-output-and-delete tuning-job-lists-its-training-jobs sagemaker-tracking-app-create-delete-lifecycle sagemaker-mlflow-app-update-settings
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeAutoMLJobV2|2xx->2xx|$.AutoMLJobSecondaryStatus
Issue-Key: sagemaker|DescribeAutoMLJobV2|2xx->2xx|$.AutoMLJobStatus
Issue-Key: sagemaker|DescribeAutoMLJobV2|2xx->2xx|$.AutoMLProblemTypeConfig.TabularJobConfig.GenerateCandidateDefinitionsOnly
Issue-Key: sagemaker|DescribeAutoMLJobV2|2xx->2xx|$.BestCandidate.InferenceContainers[*].Image
Issue-Key: sagemaker|DescribeNotebookInstance|2xx->2xx|$
Issue-Key: sagemaker|DescribeNotebookInstance|2xx->2xx|$.NotebookInstanceStatus
Issue-Key: sagemaker|StopNotebookInstance|2xx->4xx|$
Issue-Key: sagemaker|StopNotebookInstance|2xx->4xx|status
Issue-Key: sagemaker|DescribeProcessingJob|4xx->2xx|$.__type
Issue-Key: sagemaker|DescribeProcessingJob|4xx->2xx|$.message
Issue-Key: sagemaker|DescribeProcessingJob|4xx->2xx|status
Issue-Key: sagemaker|CreateProcessingJob|2xx->4xx|$.ProcessingJobArn
Issue-Key: sagemaker|CreateProcessingJob|2xx->4xx|status
Issue-Key: sagemaker|DescribeProcessingJob|4xx->2xx|$
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|4xx->2xx|$
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|4xx->2xx|status
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.MlflowVersion
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.Status
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.WeeklyMaintenanceWindowStart
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.ModelRegistrationMode
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.Url
Issue-Related: 20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker stop and delete transitions leave the resource in its previous state

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutoMLJobV2

## Description
Nine independent net-new root causes under the `sagemaker` service heading: a Stop, Start or Delete call is accepted but the resource never reaches the state AWS puts it in, so clients that poll for the terminal state hang and follow-on calls take the wrong branch. This issue bundles NINE causes (Cause 1 of 9 ... Cause 9 of 9) and ALL NINE must be closed before submitting.

Cause 1 of 9: StopAutoMLJobV2 is accepted but the job completes anyway, and the describe also omits a modeled default and publishes a real-AWS ECR host.
AWS:      Smithy: StopAutoMLJobV2 drives the job to AutoMLJobStatus=Stopped with AutoMLJobSecondaryStatus=Stopped; DescribeAutoMLJobV2 declares AutoMLProblemTypeConfig.TabularJobConfig.GenerateCandidateDefinitionsOnly (boolean, default false) and BestCandidate.InferenceContainers[].Image. Recorded AWS reports Stopped/Stopped, GenerateCandidateDefinitionsOnly=false, and no BestCandidate container image from a foreign registry.
Emulator: the describe reports AutoMLJobStatus=Completed and AutoMLJobSecondaryStatus=Completed (the poll fails because 'Completed' is in fail_on), omits GenerateCandidateDefinitionsOnly, and serves BestCandidate.InferenceContainers[0].Image pointing at a real AWS ECR registry host the emulator does not own.
Why:      a client that stops a job and waits for Stopped waits forever and then reads a success it never asked for; a client that pulls the reported container image reaches out to a registry on the public internet instead of the emulator.
Fix:      StopAutoMLJobV2's handler / AutoML job state must transition the job to Stopped and keep it there, DescribeAutoMLJobV2's serializer must emit the boolean default, and the candidate image must be minted from a host the emulator serves.
Traces:   automl-v2-tabular-job-create-stop-describe#task#8.

Cause 2 of 9: StartNotebookInstance never brings a Stopped instance back to InService.
AWS:      Smithy: StartNotebookInstance takes NotebookInstanceName; DescribeNotebookInstance's NotebookInstanceStatus enum goes Stopped -> Pending -> InService. Recorded AWS reaches InService.
Emulator: the instance stays NotebookInstanceStatus=Stopped; the fixture's poll is capped at 180s after 19 attempts.
Why:      every post-start operation is unreachable: a client cannot open the notebook, cannot create a presigned URL against a running instance, and its start-and-wait loop times out with no error to act on.
Fix:      StartNotebookInstance's handler / notebook-instance state must drive the Pending -> InService transition.
Traces:   notebook-instance-stop-update-start-lifecycle#task#9.

Cause 3 of 9: because the instance never restarts, StopNotebookInstance then refuses a call AWS accepts.
AWS:      recorded AWS answers HTTP 200 (empty body) to StopNotebookInstance on an InService instance.
Emulator: HTTP 400 ValidationException `Status (Stopped) not in ([Pending, InService]). Unable to transition to (Stopping) for Notebook Instance (<notebook-instance ARN>).`
Why:      a stop-after-start sequence fails, so a lifecycle test or cleanup routine aborts mid-teardown and leaves resources behind. The refusal is correct for a Stopped instance — the defect is that the instance should not be Stopped — but it is a second observable divergence on its own step and a fixer must re-run it.
Fix:      the same notebook-instance state machine as Cause 2; verify this step answers 200 once Start works.
Traces:   notebook-instance-stop-update-start-lifecycle#task#12.

Cause 4 of 9: DeleteProcessingJob leaves the job describable.
AWS:      Smithy: DescribeProcessingJob models ResourceNotFound (HTTP 400); the not-found sentence is recorded behavior only: `Could not find requested job with name: <ProcessingJobName>` with code ValidationException. Recorded AWS answers HTTP 400 with that body once the job is deleted.
Emulator: DescribeProcessingJob keeps answering HTTP 200 with the full job after the delete.
Why:      a client cannot tell a deleted job from a live one, so idempotent cleanup loops never terminate and "is it gone yet" checks report the job as present forever.
Fix:      DeleteProcessingJob's handler / processing-job state must remove the record, and the describe must then refuse with ValidationException and AWS's sentence.
Traces:   processing-job-delete-after-completion#task#6.

Cause 5 of 9: because the deleted job is still stored, recreating it under the same name is refused.
AWS:      recorded AWS answers HTTP 200 with ProcessingJobArn to a CreateProcessingJob that reuses the name of a deleted job — the delete frees the name.
Emulator: HTTP 400 with no ProcessingJobArn (the duplicate-name guard still sees the deleted job).
Why:      a name a client owns is permanently burned by one delete, so re-running a pipeline that uses deterministic job names fails from the second run on.
Fix:      processing-job state must free the name on delete; this is the state-removal half of Cause 4 and must be verified on the create path too.
Traces:   processing-job-delete-after-completion#task#9.

Cause 6 of 9: the same describe-after-delete divergence on the script-output fixture, where the poll runs 30 attempts.
AWS:      as Cause 4: HTTP 400 ValidationException `Could not find requested job with name: <name>`.
Emulator: HTTP 200 with the whole Completed job body for all 30 polling attempts.
Why:      a deletion-confirmation poll never converges, so teardown blocks for its full budget on every run.
Fix:      as Cause 4; this cluster is a separate replay key and must be re-run to confirm.
Traces:   processing-job-script-output-and-delete#task#11.

Cause 7 of 9: DeleteHyperParameterTuningJob leaves the tuning job describable.
AWS:      Smithy: DescribeHyperParameterTuningJob models ResourceNotFound (HTTP 400). Recorded AWS answers HTTP 400 with error code ResourceNotFound once the tuning job is deleted.
Emulator: HTTP 200 with the full Completed tuning job, for 30 polling attempts; the fixture's expected error code ResourceNotFound never appears.
Why:      as Causes 4-6, on the tuning-job family: cleanup cannot be confirmed and the name is not freed.
Fix:      DeleteHyperParameterTuningJob's handler / tuning-job state must remove the record and the describe must refuse with ResourceNotFound.
Traces:   tuning-job-lists-its-training-jobs#teardown#16.

Cause 8 of 9: DeleteMlflowApp never drives the app to Status=Deleted.
AWS:      Smithy: DescribeMlflowApp's Status targets the MlflowAppStatus enum, which includes Deleted. Recorded AWS reports Status=Deleted after the delete.
Emulator: DescribeMlflowApp keeps reporting Status=Created for 13 polling attempts (poll capped at 180s).
Why:      a client that deletes a tracking app and waits for Deleted before releasing its artifact bucket or role hangs, and a lifecycle audit reads the app as live.
Fix:      DeleteMlflowApp's handler / MLflow-app state must transition Status to Deleted.
Traces:   sagemaker-tracking-app-create-delete-lifecycle#task#8.

Cause 9 of 9: UpdateMlflowApp's settings are dropped AND the subsequent delete never reaches Deleted.
AWS:      Smithy: UpdateMlflowApp takes ModelRegistrationMode (enum) and WeeklyMaintenanceWindowStart (@pattern ^(Mon|Tue|Wed|Thu|Fri|Sat|Sun):([01]\\d|2[0-3]):([0-5]\\d)$); DescribeMlflowApp declares both plus Status. Recorded AWS reports ModelRegistrationMode=AutoModelRegistrationDisabled, WeeklyMaintenanceWindowStart='Sun:05:15' and finally Status=Deleted.
Emulator: the describe reports ModelRegistrationMode=AutoModelRegistrationEnabled, WeeklyMaintenanceWindowStart='Tue:03:30' (both the pre-update values) and Status=Created after 19 attempts.
Why:      maintenance windows and auto-registration are operational settings a client sets once and relies on; accepted-but-dropped means the app keeps registering models and maintains itself on the wrong day, and the app can never be torn down.
Fix:      UpdateMlflowApp's handler / MLflow-app state must assign the supplied members; the Deleted transition is Cause 8's fix and must be verified here too.
Traces:   sagemaker-mlflow-app-update-settings#task#10.

## Evidence
Cause 1 — automl-v2-tabular-job-create-stop-describe#task#8, DescribeAutoMLJobV2, 200 vs 200:
  $.AutoMLJobStatus and $.AutoMLJobSecondaryStatus expected 'Stopped', got 'Completed' (poll: 'Completed' is in fail_on after 3 attempts); $.AutoMLProblemTypeConfig.TabularJobConfig.GenerateCandidateDefinitionsOnly expected False, got None; $.BestCandidate.InferenceContainers[0].Image flagged host_not_own — the emulator served a real AWS ECR registry host.

Cause 2 — notebook-instance-stop-update-start-lifecycle#task#9, DescribeNotebookInstance, 200 vs 200:
  $.NotebookInstanceStatus expected 'InService', got 'Stopped'; poll: not in ['InService'] after 19 attempts, capped at 180s.

Cause 3 — notebook-instance-stop-update-start-lifecycle#task#12, StopNotebookInstance: status expected 200, got 400 with body {'__type': 'ValidationException', 'message': 'Status (Stopped) not in ([Pending, InService]). Unable to transition to (Stopping) for Notebook Instance (<arn>).'}

Cause 4 — processing-job-delete-after-completion#task#6, DescribeProcessingJob: status expected 400, got 200; $.__type expected 'ValidationException', got None; $.message expected 'Could not find requested job with name: <name>', got None.

Cause 5 — processing-job-delete-after-completion#task#9, CreateProcessingJob: status expected 200, got 400; $.ProcessingJobArn expected the job ARN, got None.

Cause 6 — processing-job-script-output-and-delete#task#11, DescribeProcessingJob: status expected 400, got 200 for 30 polling attempts, body is the full Completed job.

Cause 7 — tuning-job-lists-its-training-jobs#teardown#16, DescribeHyperParameterTuningJob: status expected 400, got 200; poll: error code None not in ['ResourceNotFound'] after 30 attempts, body is the full Completed tuning job.

Cause 8 — sagemaker-tracking-app-create-delete-lifecycle#task#8, DescribeMlflowApp, 200 vs 200:
  $.Status expected 'Deleted', got 'Created'; poll not in ['Deleted'] after 13 attempts, capped at 180s.

Cause 9 — sagemaker-mlflow-app-update-settings#task#10, DescribeMlflowApp, 200 vs 200:
  $.ModelRegistrationMode expected 'AutoModelRegistrationDisabled', got 'AutoModelRegistrationEnabled'; $.WeeklyMaintenanceWindowStart expected 'Sun:05:15', got 'Tue:03:30'; $.Status expected 'Deleted', got 'Created' after 19 attempts.

## Steps to Reproduce
Cause 1: CreateAutoMLJobV2 (tabular), StopAutoMLJobV2, then poll DescribeAutoMLJobV2 — it must reach AutoMLJobStatus=Stopped / AutoMLJobSecondaryStatus=Stopped, report GenerateCandidateDefinitionsOnly=false, and any BestCandidate image must name a host the emulator serves.
Cause 2/3: CreateNotebookInstance, wait InService, StopNotebookInstance, wait Stopped, UpdateNotebookInstance, StartNotebookInstance, poll DescribeNotebookInstance for InService, then StopNotebookInstance again (must answer 200).
Cause 4/5: CreateProcessingJob(P), wait Completed, DeleteProcessingJob(P); DescribeProcessingJob(P) must answer 400 ValidationException 'Could not find requested job with name: P', and CreateProcessingJob(P) must then answer 200 with a ProcessingJobArn.
Cause 6: same as Cause 4 on a job whose script wrote an output object; the describe-after-delete poll must converge on the 400.
Cause 7: CreateHyperParameterTuningJob(T), wait Completed, DeleteHyperParameterTuningJob(T); DescribeHyperParameterTuningJob(T) must answer 400 with code ResourceNotFound.
Cause 8: CreateMlflowApp, wait Created, DeleteMlflowApp, poll DescribeMlflowApp for Status=Deleted.
Cause 9: CreateMlflowApp with ModelRegistrationMode=AutoModelRegistrationEnabled and WeeklyMaintenanceWindowStart='Tue:03:30'; UpdateMlflowApp(ModelRegistrationMode='AutoModelRegistrationDisabled', WeeklyMaintenanceWindowStart='Sun:05:15'); the describe must report both new values, then DeleteMlflowApp must reach Deleted.
