Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.delete-hub-content-reference-from-other-hub-rejected sagemaker.hub-model-reference-presigned-urls-page-through-artifacts sagemaker.hub-presigned-urls-for-deleted-reference-rejected sagemaker.delete-unknown-notebook-lifecycle-config-rejected sagemaker.notebook-lifecycle-config-delete-unlists-and-frees-name sagemaker.inference-recommender-default-job-refused-for-model-never-created sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added sagemaker.tracking-app-listed-until-deleted sagemaker.update-action-applies-status-description-and-property-changes sagemaker.update-artifact-renames-and-rewrites-properties sagemaker.update-context-merges-properties-and-removes-named-keys sagemaker.update-trial-component-merges-and-removes-properties sagemaker.update-app-image-config-disallowed-uid-gid-rejected
Issue-Key: sagemaker|CreateHubContentReference|ValidationException
Issue-Key: sagemaker.delete-unknown-notebook-lifecycle-config-rejected|run#9|AssertionError|assert code == "ValidationException" and message.startswith("Unable to describe ") and message.endswith(" does not exist.)"), (
Issue-Key: sagemaker.notebook-lifecycle-config-delete-unlists-and-frees-name|run#16|AssertionError|assert code == "ValidationException" and message.startswith("Unable to describe ") and message.endswith(" does not exist.)"), (
Issue-Key: sagemaker.inference-recommender-default-job-refused-for-model-never-created|run#20|AssertionError|assert (code, reason) == (
Issue-Key: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added|run#19|AssertionError|assert (code, msg) == refused, (
Issue-Key: sagemaker.tracking-app-listed-until-deleted|run#31|AssertionError|assert isinstance(version, str) and _VERSION.match(version), (
Issue-Key: sagemaker.update-action-applies-status-description-and-property-changes|run#15|AssertionError|assert after["Properties"] == {"stage": "deploy", "added": "new", "keep": "yes"}, (
Issue-Key: sagemaker.update-artifact-renames-and-rewrites-properties|run#15|AssertionError|assert after["Properties"] == want, f"properties after the update were {after['Properties']!r}"
Issue-Key: sagemaker.update-context-merges-properties-and-removes-named-keys|run#13|AssertionError|assert after.get("Properties") == merged, (
Issue-Key: sagemaker.update-trial-component-merges-and-removes-properties|run#19|AssertionError|assert "Status" not in mid, f"an update without Status left Status {mid['Status']!r}"
Issue-Key: sagemaker.update-app-image-config-disallowed-uid-gid-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# sagemaker: 10 net-new causes — public-hub content references are refused, four refusal/response texts diverge from AWS, lineage Properties updates overwrite instead of merge, UpdateTrialComponent keeps an omitted Status, DescribeMlflowApp omits MlflowVersion, and UpdateAppImageConfig accepts a disallowed UID/GID pair

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentReference

## Description
Ten independent net-new root causes under the `sagemaker` service heading, reached by 13 failing checks. This issue bundles TEN causes (Cause 1 of 10 … Cause 10 of 10) and ALL TEN must be closed before submitting.

Cause 1 of 10: CreateHubContentReference refuses every well-formed SageMakerPublicHubContentArn — the AWS-managed public hub's content cannot be referenced.
Failing check ids: sagemaker.delete-hub-content-reference-from-other-hub-rejected, sagemaker.hub-model-reference-presigned-urls-page-through-artifacts, sagemaker.hub-presigned-urls-for-deleted-reference-rejected

AWS:      Smithy: CreateHubContentReference requires HubName (HubNameOrArn) and SageMakerPublicHubContentArn, whose @pattern is `^arn:[a-z0-9-\.]{1,63}:sagemaker:\w+(?:-\w+)+:aws:hub-content\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}\/Model\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,63}$` — i.e. the service hosts an `aws`-owned public hub whose Model content is addressable. It returns HubArn + HubContentArn and models ResourceInUse, ResourceLimitExceeded and ResourceNotFound (HTTP 400). Recorded AWS resolves `arn:<partition>:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<public model id>` for an ungated public JumpStart model, creates a ModelReference in the caller's own hub, and DescribeHubContent then reports HubContentStatus=Available with a HubContentVersion.
Emulator: every such call is refused with HTTP 400, code `ValidationException`, message `Requested source ARN does not exist.` The ARN is syntactically valid and names the managed hub, so this is not an input-validation outcome — the managed hub's content simply is not there.
Why:     every JumpStart-style flow is blocked at its first step: a client cannot create a model reference, cannot read it back, cannot mint presigned artifact URLs for it, and cannot exercise cross-hub isolation. The error code also misleads — AWS would answer ResourceNotFound for a source that truly does not exist, so a client branching on ValidationException treats a missing-resource condition as a malformed request and does not retry or fall back.
Fix:      hub state must seed the AWS-managed SageMakerPublicHub (under the `aws` account namespace the ARN pattern mandates) with at least the public Model content the references address, and CreateHubContentReference's handler must resolve SageMakerPublicHubContentArn against it; a genuinely absent source must be refused as ResourceNotFound, not ValidationException.
Not covered by the open issue 20261022T210606Z-sagemaker-associatetrialcomponent-deletenotebookinstance-createpipeline-from-s3-answer-notimplemented.md: its Cause 4 describes the same missing managed hub, but its replay key for that cause is `sagemaker|ListHubContents|ResourceNotFound` and its trace ids are create-hub-content-reference-nonexistent-hub-rejected / -permission-denied. The report lists these three checks as neither already filed nor owned, and they fail on CreateHubContentReference with a different code and message, so they are not gated by that issue.
Traces:   sagemaker.delete-hub-content-reference-from-other-hub-rejected, sagemaker.hub-model-reference-presigned-urls-page-through-artifacts, sagemaker.hub-presigned-urls-for-deleted-reference-rejected (all [error]).

Cause 2 of 10: the not-found refusal for a notebook-instance lifecycle configuration is worded by the emulator rather than by AWS, on both the delete and the describe path.
Failing check ids: sagemaker.delete-unknown-notebook-lifecycle-config-rejected, sagemaker.notebook-lifecycle-config-delete-unlists-and-frees-name

AWS:      Smithy: DeleteNotebookInstanceLifecycleConfig takes only NotebookInstanceLifecycleConfigName (len 0..63, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9])*$) and declares NO modeled errors; DescribeNotebookInstanceLifecycleConfig likewise. So the refusal is the service-common ValidationException and its message is recorded behavior only. The recorded sentence is `Unable to describe Notebook Instance Lifecycle Config '<arn>'. (Details: Notebook Instance Lifecycle Config does not exist.)` — fixed text is everything outside <arn>, and the single variable part is the full lifecycle-configuration ARN (arn:<partition>:sagemaker:<region>:<account>:notebook-instance-lifecycle-config/<name from the request>), wrapped in SINGLE quotes, with the `(Details: …)` clause present. Both checks assert exactly that shape: code ValidationException, message starting `Unable to describe ` and ending ` does not exist.)`.
Emulator: the status and code agree (400 / ValidationException) but the message starts with neither `Unable to describe ` nor ends with ` does not exist.)` — the emulator's own sentence is served instead, dropping the `(Details: …)` clause, on the delete of a never-created name and on the describe after a successful delete.
Why:     a client that reads SageMakerated refusal text — a CloudFormation custom-resource handler, a CDK/retry wrapper, a runbook or an idempotent-delete wrapper — cannot recognise the "the config is gone" condition, because the clause that distinguishes it from other describe failures is absent. Error-class discrimination that works against AWS silently fails here.
Fix:      the shared refusal-message builder in this service's state module that the notebook-instance-lifecycle-config handlers call (crate::state::notebook_instance_lifecycle_config_not_found, reached through crate::scaffolded::Scaffolded::validation) — it must emit AWS's fixed sentence, single-quoting the computed ARN and appending the `(Details: Notebook Instance Lifecycle Config does not exist.)` clause. Every caller, delete and describe alike, inherits the fix.
Related but not covering these checks: open issue 20261204T190311Z-cloudformation-sagemaker-describenotebookinstancelifecycleconfig-s-not-found-refusal-uses.md names the same wording defect but carries only cloudformation__sagemaker.cfn-notebook-lifecycle-config-round-trip as its trace id and is filed under a different service heading; these two sagemaker-heading checks are listed as neither already filed nor owned, and one of them exercises the DELETE path that issue does not claim.
Traces:   sagemaker.delete-unknown-notebook-lifecycle-config-rejected, sagemaker.notebook-lifecycle-config-delete-unlists-and-frees-name (both mismatch).

Cause 3 of 10: CreateInferenceRecommendationsJob's refusal for a model that was never created omits AWS's "Failed to describe model due to validation failure with following error: " wrapper.
Failing check ids: sagemaker.inference-recommender-default-job-refused-for-model-never-created

AWS:      Smithy: CreateInferenceRecommendationsJob requires JobName, JobType, RoleArn and InputConfig, and models only ResourceInUse and ResourceLimitExceeded — so the missing-model refusal is the service-common ValidationException (HTTP 400) and its message is recorded behavior only. The recorded message is `Failed to describe model due to validation failure with following error: Could not find model "<ModelName from InputConfig>".` optionally followed by the per-call ` (Service: …)` trailer, which the check strips before grading. Fixed text: `Failed to describe model due to validation failure with following error: Could not find model "` and `".`; the variable part is the model name taken from the request's InputConfig.ModelName.
Emulator: same code (ValidationException) and status, but the message is only the inner clause — `Could not find model "<name>".` — with the `Failed to describe model due to validation failure with following error: ` wrapper absent.
Why:     the wrapper is what tells a caller the refusal came from the recommender's describe-model preflight rather than from the recommender's own input validation; a client or runbook matching AWS's sentence does not match, and an operator cannot tell which stage rejected the job.
Fix:      CreateInferenceRecommendationsJob's handler validation — the model-resolution preflight must wrap the inner "Could not find model" clause in AWS's sentence before raising the ValidationException.
Traces:   sagemaker.inference-recommender-default-job-refused-for-model-never-created (mismatch).

Cause 4 of 10: FeatureStore PutRecord's undeclared-feature refusal uses a different code and a different sentence from AWS.
Failing check ids: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added

AWS:      recorded behavior only for the message (the operation lives in the SageMaker FeatureStore Runtime model, services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/, where PutRecord models ValidationError, InternalFailure, ServiceUnavailable and AccessForbidden). The recorded refusal for a Record carrying a FeatureName absent from the group's FeatureDefinitions is HTTP 400, code `ValidationError`, message `Validation Error: Provided values for Feature(s) [<comma-separated undeclared feature names>] which don't exist in FeatureGroup [<FeatureGroupName from the request>].` Fixed text: `Validation Error: Provided values for Feature(s) [`, `] which don't exist in FeatureGroup [`, `].`; the variable parts are the offending feature names from the request's Record and the feature-group name from the request.
Emulator: the code matches (ValidationError) but the message is `Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<name>].` — the bracketed list of offending feature names is replaced by the fixed phrase `contain invalid entries`.
Why:     the whole diagnostic value of this refusal is the list of names the caller must either drop or add to the group; the emulator removes it, so a client widening a feature group (or a pipeline that retries after UpdateFeatureGroup) cannot learn which features were rejected and must guess.
Fix:      PutRecord's validation in the FeatureStore runtime write path — collect the record's feature names that are not in the group's definitions and render them as a comma-separated list inside the brackets, instead of emitting a constant phrase.
Traces:   sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added (mismatch).

Cause 5 of 10: DescribeMlflowApp and ListMlflowApps do not report MlflowVersion.
Failing check ids: sagemaker.tracking-app-listed-until-deleted

AWS:      Smithy: DescribeMlflowApp's output declares `MlflowVersion` targeting MlflowVersion (string, @length 0..16, @pattern ^[0-9]*.[0-9]*.[0-9]*$), ListMlflowApps accepts MlflowVersion as a filter, and the summaries it returns carry it. Recorded AWS populates the member on a Created app with the dotted version of the MLflow server it runs (e.g. a MAJOR.MINOR.PATCH triple), and the listed summary's MlflowVersion equals the describe's.
Emulator: DescribeMlflowApp returns the app as Created with the right Arn/Name/ArtifactStoreUri/RoleArn/ModelRegistrationMode but `MlflowVersion` is absent (reads back as None), so no dotted version is served and the describe/list agreement cannot hold either.
Why:     MlflowVersion is how a client picks a compatible MLflow client library and how it filters apps by version via ListMlflowApps; with the member absent, version negotiation fails and a filtered listing can never match.
Fix:      MLflow-app state and the DescribeMlflowApp / ListMlflowApps serializers — the app must be created with a concrete MLflow version and both responses must emit it (the same value in both).
Traces:   sagemaker.tracking-app-listed-until-deleted (mismatch).

Cause 6 of 10: UpdateAction replaces the stored Properties map instead of merging the supplied keys into it.
Failing check ids: sagemaker.update-action-applies-status-description-and-property-changes

AWS:      Smithy: UpdateAction takes Properties (LineageEntityParameters map, 0..30) and PropertiesToRemove (list of keys) side by side, and models ConflictException / ResourceNotFound (400). Recorded AWS applies them as a merge-and-delete: keys present in Properties are inserted or overwritten, keys named in PropertiesToRemove are deleted, and keys the request mentions in NEITHER list are left untouched. A later Description-only update changes no properties at all.
Emulator: the request's Properties map becomes the entity's whole property map — keys that were stored and not mentioned are silently dropped.
Why:     the two-member API is unusable: a client that wants to set one property must first read every other property and resend them all, and any concurrent writer's keys are destroyed. Lineage metadata accumulated by other producers is lost on every partial update.
Fix:      UpdateAction's handler / lineage-entity state — merge Properties into the stored map and apply PropertiesToRemove as deletions, rather than assigning the request's map.
Traces:   sagemaker.update-action-applies-status-description-and-property-changes (mismatch).

Cause 7 of 10: UpdateArtifact replaces the stored Properties map instead of merging the supplied keys into it.
Failing check ids: sagemaker.update-artifact-renames-and-rewrites-properties

AWS:      Smithy: UpdateArtifact takes Properties (ArtifactProperties map, 0..30) and PropertiesToRemove together, modelling ConflictException / ResourceNotFound (400). The member's own documentation prose reads "The new list of properties. Overwrites the current property list", but the recorded behavior is a merge-and-delete and the recording governs: after Properties={stage:curated, rows:120} with PropertiesToRemove=[owner] over a stored {owner, stage, format}, AWS reports {stage:curated, rows:120, format:<unchanged>} — the unmentioned key survives.
Emulator: the stored map becomes exactly the request's Properties, so the unmentioned key is dropped.
Why:     same as Cause 6 — a partial property update destroys metadata the caller never named, so read-modify-write is mandatory and concurrent producers overwrite each other.
Fix:      UpdateArtifact's handler / artifact state — merge Properties and apply PropertiesToRemove as deletions.
Traces:   sagemaker.update-artifact-renames-and-rewrites-properties (mismatch).

Cause 8 of 10: UpdateContext replaces the stored Properties map instead of merging the supplied keys into it.
Failing check ids: sagemaker.update-context-merges-properties-and-removes-named-keys

AWS:      Smithy: UpdateContext takes Properties (LineageEntityParameters map, 0..30) and PropertiesToRemove together, modelling ConflictException / ResourceNotFound (400). Recorded AWS merges: sending stage=curated and tier=gold over a stored stage=raw, owner=team-a yields {owner:team-a, stage:curated, tier:gold}.
Emulator: yields {stage:curated, tier:gold} — the unmentioned `owner` key is gone although no PropertiesToRemove named it.
Why:     same as Causes 6 and 7, on the context entity.
Fix:      UpdateContext's handler / context state — merge Properties and apply PropertiesToRemove as deletions.
Traces:   sagemaker.update-context-merges-properties-and-removes-named-keys (mismatch).

Cause 9 of 10: UpdateTrialComponent keeps the previously stored Status when the update omits Status, instead of clearing it.
Failing check ids: sagemaker.update-trial-component-merges-and-removes-properties

AWS:      Smithy: UpdateTrialComponent's optional members include Status (TrialComponentStatus {PrimaryStatus, Message}), DisplayName, StartTime, EndTime and the Parameters/artifacts maps with their *ToRemove lists; it models ConflictException / ResourceNotFound (400). Recorded AWS treats Status differently from the other optional members: an update that omits DisplayName/StartTime keeps them, but an update that omits Status CLEARS the stored status, so the following DescribeTrialComponent omits `Status` entirely. A later update that supplies Status={PrimaryStatus:Completed, Message:…} sets it again and it reads back verbatim.
Emulator: after an update that sends only Parameters and OutputArtifacts, DescribeTrialComponent still reports `Status: {'PrimaryStatus': 'InProgress'}` — the value the create set — where AWS reports no Status member at all.
Why:     a client that reads a trial component's Status to decide whether a stage is still running sees a stale InProgress that no writer is maintaining, and a client that distinguishes "absent" from "set" (round-trip tooling, experiment dashboards) sees a field AWS does not return at that point in the lifecycle.
Fix:      UpdateTrialComponent's handler / trial-component state — an absent Status member must clear the stored status (it is not a "leave unchanged" member like DisplayName), and the DescribeTrialComponent serializer must omit the member when no status is stored.
Traces:   sagemaker.update-trial-component-merges-and-removes-properties (mismatch).

Cause 10 of 10: UpdateAppImageConfig accepts a DefaultUid/DefaultGid pair AWS refuses, and silently applies it.
Failing check ids: sagemaker.update-app-image-config-disallowed-uid-gid-rejected

AWS:      Smithy: UpdateAppImageConfig takes KernelGatewayImageConfig, whose FileSystemConfig declares DefaultUid and DefaultGid as integers @range 0..65535 (defaults 1000 and 100) and models only ResourceNotFound — so the pairing rule is not expressible in the model and is recorded/documented behavior (API_FileSystemConfig: only the 1000/100 and 0/0 pairs are permitted). Recorded AWS refuses any other pair with HTTP 400, code `ValidationException`, message `DefaultUid and DefaultGid have disallowed values [<uid>, <gid>], allowed values are [1000,100], and [0,0].` Fixed text: `DefaultUid and DefaultGid have disallowed values [`, `, `, `], allowed values are [1000,100], and [0,0].`; the variable parts are the two values from the request. The stored FileSystemConfig is left untouched, and the same update with the 0/0 pair succeeds.
Emulator: the disallowed pair is accepted — UpdateAppImageConfig answers HTTP 200 with the AppImageConfigArn — so no refusal is raised and the out-of-policy UID/GID is persisted.
Why:     this is an overly-permissive accept: a client gets a 200 for a configuration AWS would never store, the app image then mounts the user's EFS home directory under an unsupported POSIX identity, and the divergence only surfaces later (or in production) rather than at the API boundary. A negative test or an IaC validation gate that relies on the refusal passes wrongly.
Fix:      UpdateAppImageConfig's input validation (and the same rule wherever CreateAppImageConfig validates FileSystemConfig) — reject any DefaultUid/DefaultGid pair other than 1000/100 and 0/0 with the ValidationException sentence above and leave the stored KernelGatewayImageConfig unchanged.
Traces:   sagemaker.update-app-image-config-disallowed-uid-gid-rejected (mismatch).

## Evidence
Cause 1 — three [error] checks, identical exception:
  botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the CreateHubContentReference operation: Requested source ARN does not exist.
raised from sagemaker.delete-hub-content-reference-from-other-hub-rejected, sagemaker.hub-model-reference-presigned-urls-page-through-artifacts and sagemaker.hub-presigned-urls-for-deleted-reference-rejected. The request is CreateHubContentReference(HubName=<caller's fresh hub>, SageMakerPublicHubContentArn="arn:<partition>:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<public model id>", HubContentName=<fresh>). Expected: 200 with HubArn + HubContentArn, then DescribeHubContent(HubContentType='ModelReference') reaching HubContentStatus=Available. Actual: HTTP 400 ValidationException as above; no reference is created, so none of the downstream presigned-URL or cross-hub-isolation assertions is reached.

Cause 2 — [mismatch] sagemaker.delete-unknown-notebook-lifecycle-config-rejected:
  assert code == "ValidationException" and message.startswith("Unable to describe ") and message.endswith(" does not exist.)")
  AssertionError: deleting a never-created config answered 'ValidationException' with a message not naming it as nonexistent
[mismatch] sagemaker.notebook-lifecycle-config-delete-unlists-and-frees-name, same assertion on the post-delete describe:
  AssertionError: describe after delete answered 'ValidationException' with a message not naming the config as nonexistent
Status and code agree (400 / ValidationException); only the sentence diverges. Required template: "Unable to describe Notebook Instance Lifecycle Config '{arn}'. (Details: Notebook Instance Lifecycle Config does not exist.)" with {arn} = arn:<partition>:sagemaker:<region>:<account>:notebook-instance-lifecycle-config/<name from the request>.

Cause 3 — [mismatch] sagemaker.inference-recommender-default-job-refused-for-model-never-created:
  assert (code, reason) == ("ValidationException", "Failed to describe model due to validation failure with following error: Could not find model \"<model name>\".")
  AssertionError: CreateInferenceRecommendationsJob for a model never created was refused with 'ValidationException': 'Could not find model "<model name>".'
(The generated model name is a per-run value filling the template.)

Cause 4 — [mismatch] sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added:
  expected ('ValidationError', 'Validation Error: Provided values for Feature(s) [coupon_code] which don\'t exist in FeatureGroup [<group>].')
  got      ('ValidationError', "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<group>].")
(The feature name coupon_code comes from the request's Record and the group name from the request; the requirement is that the undeclared names are listed.)

Cause 5 — [mismatch] sagemaker.tracking-app-listed-until-deleted:
  version = desc.get("MlflowVersion"); assert isinstance(version, str) and _VERSION.match(version)
  AssertionError: MlflowVersion is not a dotted version: None
The preceding assertion on Arn/Name/ArtifactStoreUri/RoleArn/ModelRegistrationMode passed, so only MlflowVersion is missing; the later ListMlflowApps summary comparison on (Name, Status, MlflowVersion) was never reached.

Cause 6 — [mismatch] sagemaker.update-action-applies-status-description-and-property-changes:
  AssertionError: expected stage overwritten, added set, owner removed and keep untouched; got {'stage': 'deploy', 'added': 'new'}
Request: UpdateAction(Status='Completed', Description=…, Properties={stage:deploy, added:new}, PropertiesToRemove=['owner']) over a stored {owner, stage, keep:yes}. Expected {'stage':'deploy','added':'new','keep':'yes'}.

Cause 7 — [mismatch] sagemaker.update-artifact-renames-and-rewrites-properties:
  AssertionError: properties after the update were {'stage': 'curated', 'rows': '120'}
Request: UpdateArtifact(ArtifactName=<renamed>, Properties={stage:curated, rows:120}, PropertiesToRemove=['owner']) over a stored {owner:team-a, stage:raw, format:csv}. Expected {'stage':'curated','rows':'120','format':'csv'}.

Cause 8 — [mismatch] sagemaker.update-context-merges-properties-and-removes-named-keys:
  AssertionError: after sending stage=curated and tier=gold over stage=raw and owner=team-a the context holds {'stage': 'curated', 'tier': 'gold'}, expected {'owner': 'team-a', 'stage': 'curated', 'tier': 'gold'}

Cause 9 — [mismatch] sagemaker.update-trial-component-merges-and-removes-properties:
  # An update that omits Status clears the stored Status, unlike the other omitted members.
  assert "Status" not in mid
  AssertionError: an update without Status left Status {'PrimaryStatus': 'InProgress'}
The Parameters merge and the artifact assertions before it passed, so only the Status-clearing rule diverges.

Cause 10 — [mismatch] sagemaker.update-app-image-config-disallowed-uid-gid-rejected:
  got = _refusal(lambda: sm.update_app_image_config(AppImageConfigName=name, KernelGatewayImageConfig=_kernel_config(2001, 2002)))
  AssertionError: expected a refusal, but the call succeeded: {'AppImageConfigArn': 'arn:aws:sagemaker:<region>:<account>:app-image-config/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
Expected: HTTP 400 ValidationException "DefaultUid and DefaultGid have disallowed values [2001, 2002], allowed values are [1000,100], and [0,0]." (2001/2002 are the request's values filling the template) with the stored FileSystemConfig unchanged. Actual: HTTP 200. The ARN, region, account, generated name and date header are per-run values.

## Steps to Reproduce
Cause 1:
1. CreateHub(HubName=H); wait for HubStatus=InService.
2. CreateHubContentReference(HubName=H, SageMakerPublicHubContentArn="arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/autogluon-classification-ensemble", HubContentName=R).
3. Expected: 200 with HubArn + HubContentArn, then DescribeHubContent(HubName=H, HubContentType='ModelReference', HubContentName=R) reaching Available. Observed: HTTP 400 ValidationException "Requested source ARN does not exist."
4. The same refusal reproduces with any public model id matching the SageMakerPublicHubContentArn pattern (e.g. xgboost-classification-model).

Cause 2:
1. DeleteNotebookInstanceLifecycleConfig(NotebookInstanceLifecycleConfigName=N) for a name never created. Expected 400 ValidationException "Unable to describe Notebook Instance Lifecycle Config '<arn for N>'. (Details: Notebook Instance Lifecycle Config does not exist.)"; observe the emulator's own sentence.
2. CreateNotebookInstanceLifecycleConfig(N2, OnStart=[{Content:<base64>}]), DeleteNotebookInstanceLifecycleConfig(N2), then DescribeNotebookInstanceLifecycleConfig(N2) — same expected sentence, same divergence.

Cause 3:
1. Create an IAM role trusting sagemaker.amazonaws.com.
2. CreateInferenceRecommendationsJob(JobName=J, JobType='Default', RoleArn=<role>, InputConfig={'ModelName': M}) where M was never created.
3. Expected: 400 ValidationException "Failed to describe model due to validation failure with following error: Could not find model \"M\"." (plus the optional " (Service: …)" trailer). Observed: the message without the wrapper.

Cause 4:
1. CreateFeatureGroup with FeatureDefinitions [order_id:String, written_at:String, amount:Fractional]; wait for Created.
2. PutRecord with those three features (succeeds), then PutRecord adding a fourth feature coupon_code that is not declared.
3. Expected: 400 ValidationError "Validation Error: Provided values for Feature(s) [coupon_code] which don't exist in FeatureGroup [<group>]." Observed: the same code with "contain invalid entries" in place of the name list.

Cause 5:
1. CreateMlflowApp with an S3 ArtifactStoreUri and an execution role; poll DescribeMlflowApp until Status=Created.
2. Read MlflowVersion from the describe. Expected a MAJOR.MINOR.PATCH string; observed absent. Then ListMlflowApps and read the summary's MlflowVersion — it must equal the describe's.

Causes 6/7/8:
1. CreateAction(Properties={owner:…, stage:raw, keep:yes}) / CreateArtifact(Properties={owner:team-a, stage:raw, format:csv}) / CreateContext(Properties={stage:raw, owner:team-a}).
2. Call UpdateAction / UpdateArtifact / UpdateContext supplying only SOME keys in Properties (plus PropertiesToRemove for one existing key where the check does).
3. Describe the entity. Expected: supplied keys overwritten/added, PropertiesToRemove keys deleted, UNMENTIONED keys still present. Observed: only the keys the request supplied remain.

Cause 9:
1. CreateTrialComponent(TrialComponentName=T, DisplayName=…, Status={PrimaryStatus:'InProgress'}, StartTime=…, Parameters=…, InputArtifacts=…); DescribeTrialComponent confirms Status={PrimaryStatus:'InProgress'}.
2. UpdateTrialComponent(TrialComponentName=T, Parameters={…}, OutputArtifacts={…}) — no Status member.
3. DescribeTrialComponent. Expected: no Status member at all (DisplayName and StartTime unchanged). Observed: Status={'PrimaryStatus': 'InProgress'}.
4. UpdateTrialComponent(..., Status={PrimaryStatus:'Completed', Message:'finished cleanly'}) must then read back verbatim.

Cause 10:
1. CreateAppImageConfig(AppImageConfigName=A, KernelGatewayImageConfig with FileSystemConfig DefaultUid=1000, DefaultGid=100); poll DescribeAppImageConfig until that FileSystemConfig is stored.
2. UpdateAppImageConfig(AppImageConfigName=A, KernelGatewayImageConfig with DefaultUid=2001, DefaultGid=2002).
3. Expected: 400 ValidationException "DefaultUid and DefaultGid have disallowed values [2001, 2002], allowed values are [1000,100], and [0,0]." and DescribeAppImageConfig still showing 1000/100. Observed: HTTP 200 and the pair applied.
4. Confirm the 0/0 pair is still accepted after the fix.
