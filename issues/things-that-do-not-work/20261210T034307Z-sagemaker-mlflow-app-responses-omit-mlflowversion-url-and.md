Issue-Source: trace-sweep-divergence
Issue-Trace: mlflow-app-presigned-url-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mlflow-app-presigned-url-lifecycle sagemaker-mlflow-app-update-settings sagemaker-tracking-app-create-delete-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateMlflowApp|2xx->2xx|$.Arn
Issue-Related: 20261210T034307Z-sagemaker-stop-and-delete-transitions-leave-the-resource.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker MLflow app responses omit MlflowVersion, Url and the maintenance window

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMlflowApp

## Description
Four independent net-new root causes under the `sagemaker` service heading on the MLflow-app surface: DescribeMlflowApp omits three declared members and CreateMlflowApp's ARN does not match the recorded shape. This issue bundles FOUR causes (Cause 1 of 4 ... Cause 4 of 4) and ALL FOUR must be closed before submitting.

Note on an existing issue: the open behavioral issue 20261209T113836Z-sagemaker-10-net-new-causes-public-hub-content.md names the missing MlflowVersion as its Cause 5, grounded in the behavioral check sagemaker.tracking-app-listed-until-deleted. The replay report lists these wire clusters as neither already filed nor owned (no owning issue carries their replay keys), so they are filed here with their own fixture/step bindings; a fixer closing both should expect one shared fix for the MlflowVersion half.

Cause 1 of 4: DescribeMlflowApp omits MlflowVersion, Url and WeeklyMaintenanceWindowStart.
AWS:      Smithy: DescribeMlflowApp's output declares MlflowVersion (@length 0..16, @pattern ^[0-9]*.[0-9]*.[0-9]*$) and WeeklyMaintenanceWindowStart (@length 0..9, @pattern ^(Mon|Tue|Wed|Thu|Fri|Sat|Sun):([01]\\d|2[0-3]):([0-5]\\d)$); the tracking URL is likewise reported for a Created app. Recorded AWS reports a dotted MLflow version, a tracking URL and a day:hh:mm window on every describe of a Created app.
Emulator: all three members are absent from the response.
Why:      MlflowVersion is how a client chooses a compatible MLflow client library (and how ListMlflowApps filters by version); Url is the tracking endpoint the client must point at — without it the app is unusable; the maintenance window is the operational field a scheduler reads. All three are silently missing rather than refused.
Fix:      MLflow-app state must carry a concrete MLflow version, a tracking URL and a default maintenance window at create time, and DescribeMlflowApp's serializer must emit all three.
Traces:   mlflow-app-presigned-url-lifecycle#task#5.

Cause 2 of 4: the same describe omits MlflowVersion and Url on the update-settings fixture.
AWS:      as Cause 1.
Emulator: MlflowVersion and Url absent (this app's WeeklyMaintenanceWindowStart was supplied at create time and is reported).
Why:      as Cause 1 — the app has no usable tracking endpoint and no version to negotiate against.
Fix:      as Cause 1; this is a separate replay key and must be re-run to confirm.
Traces:   sagemaker-mlflow-app-update-settings#task#5.

Cause 3 of 4: the same describe omits MlflowVersion and WeeklyMaintenanceWindowStart on the tracking-app fixture, where no window was supplied at create time.
AWS:      as Cause 1: AWS reports a window even when the create request omits it, i.e. the member has a service-assigned default.
Emulator: both members absent, so nothing shows that a maintenance window exists at all.
Why:      a client that reads the window to plan around maintenance sees no window and assumes none applies.
Fix:      the create path must assign a default WeeklyMaintenanceWindowStart when the request omits one; the serializer must emit it.
Traces:   sagemaker-tracking-app-create-delete-lifecycle#task#6.

Cause 4 of 4: CreateMlflowApp's returned Arn does not match the recorded ARN shape.
AWS:      Smithy: CreateMlflowApp returns Arn targeting MlflowAppArn, @length 1..128 with @pattern ^arn:aws[a-z\\-]*:sagemaker:[a-z0-9\\-]*:[0-9]{12}:mlflow-app/ — the resource segment after `mlflow-app/` is what AWS mints. Recorded behavior only for that segment's shape; the recording asserts the member's shape rather than a literal value.
Emulator: the shape assertion fails on the returned `arn:aws:sagemaker:<region>:<account>:mlflow-app/<32 hex characters>` — the emulator's resource segment is a 32-character digest, which is not the shape the recording accepts. Hypothesis: AWS mints the segment from the app name (as the sibling SageMaker resources do) rather than from an opaque digest.
Why:      a client that derives an app's ARN from its name — or reads the name back out of an ARN it was handed, as IaC and tagging tools do — cannot round-trip between the two here.
Fix:      the ARN minting in CreateMlflowApp's handler / MLflow-app state must produce the recorded resource-segment shape and the same ARN must be served by DescribeMlflowApp and ListMlflowApps.
Traces:   mlflow-app-presigned-url-lifecycle#task#4 (cluster also covers sagemaker-mlflow-app-update-settings#task#4).

## Evidence
Cause 1 — mlflow-app-presigned-url-lifecycle#task#5, DescribeMlflowApp, 200 vs 200:
  $.MlflowVersion, $.Url and $.WeeklyMaintenanceWindowStart all expected present (shaped), got None.

Cause 2 — sagemaker-mlflow-app-update-settings#task#5, DescribeMlflowApp, 200 vs 200:
  $.MlflowVersion and $.Url expected present (shaped), got None.

Cause 3 — sagemaker-tracking-app-create-delete-lifecycle#task#6, DescribeMlflowApp, 200 vs 200:
  $.MlflowVersion and $.WeeklyMaintenanceWindowStart expected present (shaped), got None.

Cause 4 — mlflow-app-presigned-url-lifecycle#task#4 (and sagemaker-mlflow-app-update-settings#task#4), CreateMlflowApp, 200 vs 200:
  $.Arn failed the shape assertion; the emulator served 'arn:aws:sagemaker:<region>:<account>:mlflow-app/<32-hex digest>'. The region, account and digest are per-run values; the requirement is the resource-segment shape, not those values.

## Steps to Reproduce
Cause 1/2/3: CreateMlflowApp(Name=A, ArtifactStoreUri=s3://<bucket>/apps/, RoleArn=R) — once with WeeklyMaintenanceWindowStart supplied and once without — poll DescribeMlflowApp until Status=Created, then read MlflowVersion (dotted MAJOR.MINOR.PATCH), Url (the tracking endpoint) and WeeklyMaintenanceWindowStart (Day:hh:mm). All three must be present in both cases.
Cause 4: from the same CreateMlflowApp response, read Arn — its resource segment must match the recorded shape and must be identical to the Arn later reported by DescribeMlflowApp and ListMlflowApps.
