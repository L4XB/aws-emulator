Issue-Source: trace-sweep-divergence
Issue-Trace: aas-predictive-scaling-forecast-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aas-predictive-scaling-forecast-lifecycle applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|DescribeScalingPolicies|2xx->2xx|$.ScalingPolicies[*].CreationTime
Issue-Key: application-autoscaling|GetPredictiveScalingForecast|4xx->4xx|$.Message
Issue-Key: application-autoscaling|DescribeScalableTargets|2xx->2xx|$.ScalableTargets[*].CreationTime
Issue-Key: application-autoscaling|DescribeScheduledActions|2xx->2xx|$.ScheduledActions[*].CreationTime
Issue-Commit: 03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34

# application-autoscaling: 4 net-new causes — epoch-second CreationTime carries microsecond precision, and GetPredictiveScalingForecast's unknown-policy refusal uses a non-AWS message

> _Note: this issue was identified against the code base at commit `03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingPolicies

## Description
4 net-new causes in the application-autoscaling emulator, found by replaying the simparity-wire-aws-v1 wire corpus. Causes 1, 3 and 4 share one root cause (the crate's epoch-seconds timestamp mint keeps the full sub-second float the system clock hands it, instead of the millisecond precision AWS emits); cause 2 is an independent error-message defect on GetPredictiveScalingForecast. All four must be closed before this issue is submitted.

Cause 1 of 4: DescribeScalingPolicies — ScalingPolicies[].CreationTime precision.
AWS: Smithy: ScalingPolicy.CreationTime is @required and targets com.amazonaws.applicationautoscaling#TimestampType, a plain timestamp with NO @timestampFormat, so under awsJson1_1 it is serialized as an epoch-seconds JSON number ("The Unix timestamp for when the scaling policy was created"). Recorded behavior only for the precision: the recorded AWS responses carry an epoch-seconds number with at most millisecond precision (three fractional digits) — the sibling fixture is named for exactly that contract (applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps). Status 200, no error.
Emulator: answers 200, but $.ScalingPolicies[0].CreationTime is an epoch-seconds float carrying seven fractional digits (a value of the form 1796814415.8515942), so the recorded timestamp SHAPE assertion fails (`value_mismatch (expected '<shaped-not-asserted>', got <epoch float>)`). The divergence is in the number's form, not in the per-run clock value.
Why: a client that parses the member into a millisecond-precision date type, re-serializes it and compares or hashes it against the server's copy gets a value AWS would never have emitted, so equality round-trips fail; SDK/CLI output also shows sub-second digits AWS does not produce.
Fix: the shared epoch-seconds timestamp mint in this crate's state module (the helper that converts a stored SystemTime into the modeled DateTime), reached from the DescribeScalingPolicies response path via the ScalingPolicy report builder: truncate to millisecond precision before the number is written.
Traces: aas-predictive-scaling-forecast-lifecycle#task#8.

Cause 2 of 4: GetPredictiveScalingForecast — the refusal for a PolicyName that names no policy uses a message AWS does not use.
AWS: Smithy: GetPredictiveScalingForecast models only InternalServiceException (500) and ValidationException (400) — "An exception was thrown for a validation issue. Review the available parameters for the API request" — so a PolicyName that names no predictive scaling policy is answered 400 ValidationException. Recorded behavior for the wording: AWS's message is the fixed text "No predictive scaling policy with the name " + <the PolicyName from the request> + " found. Verify the policy name and try again." — i.e. the only variable part is the requested policy name; the message reports ONLY what the request asked for, and names neither the service namespace, nor the resource id, nor the scalable dimension, nor what is stored under that name instead.
Emulator: answers 400 ValidationException (status matches) but with a different message: the fixed text "No predictive scaling policy found for service namespace: ", ", resource ID: ", ", scalable dimension: ", ", policy name: " interpolated with the request's ServiceNamespace, ResourceId, ScalableDimension and PolicyName. Note the crate already contains the AWS wording for its neighbouring branch (the policy exists but is not predictive / carries no predictive configuration), so only the policy-absent branch diverges.
Why: a client that matches on the refusal text — error-message assertions in tests, log scrapers, user-facing passthrough of the validation message — does not recognise the refusal, and the emulator leaks the full target triple into a message AWS keeps to the policy name.
Fix: the GetPredictiveScalingForecast handler's policy-lookup branch — route the policy-absent case through the same refusal constructor the not-a-predictive-policy branch already uses, so both emit AWS's single message template.
Traces: aas-predictive-scaling-forecast-lifecycle#task#10.

Cause 3 of 4: DescribeScalableTargets — ScalableTargets[].CreationTime precision.
AWS: Smithy: ScalableTarget.CreationTime is @required and targets TimestampType (plain timestamp, no @timestampFormat) — "The Unix timestamp for when the scalable target was created" — serialized as an epoch-seconds number; recorded behavior only: at most millisecond precision.
Emulator: answers 200 with $.ScalableTargets[0].CreationTime as a seven-fractional-digit epoch float (e.g. of the form 1796814427.1876576), failing the shape assertion.
Why: as cause 1, for every scalable target a listing returns.
Fix: same epoch-seconds mint, reached through the ScalableTarget report builder used by the DescribeScalableTargets response path.
Traces: applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps#task#5.

Cause 4 of 4: DescribeScheduledActions — ScheduledActions[].CreationTime precision.
AWS: Smithy: ScheduledAction.CreationTime is @required and targets TimestampType (plain timestamp, no @timestampFormat) — "The date and time that the scheduled action was created" — serialized as an epoch-seconds number; recorded behavior only: at most millisecond precision.
Emulator: answers 200 with $.ScheduledActions[0].CreationTime as a seven-fractional-digit epoch float (e.g. of the form 1796814427.201883), failing the shape assertion.
Why: as cause 1; additionally this crate derives a scheduled action's next occurrence from its stored creation time, so the sub-second remainder is carried into schedule arithmetic that AWS performs on whole/millisecond instants.
Fix: same epoch-seconds mint — applied where PutScheduledAction stamps the action's creation time and where DescribeScheduledActions serializes it.
Traces: applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps#task#6.

Related open issue, which does NOT cover these: 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md reports the same class of defect for bedrock-agentcore-control's restJson1 serializer; the mint diverging here is this crate's own awsJson1_1 state helper and is not reached by that fix.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout: 164 steps, 160 passed, 4 mismatched, score 97.6%, bootstrap_signal false (the service is up and serving — /__admin/health 200). All four diverging clusters are service=application-autoscaling, verdict=mismatch, none carrying stub_path or owned_by.

Cause 1 — fixture aas-predictive-scaling-forecast-lifecycle, step task#8, DescribeScalingPolicies, expected 200 / actual 200: `$.ScalingPolicies[0].CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1796814415.8515942)`. divergence_key `service=application-autoscaling|DescribeScalingPolicies|status=200->200|keys=$.ScalingPolicies[0].CreationTime`. Expected shape: epoch seconds with at most 3 fractional digits; actual carries 7. The digits are the requirement, the literal value is a per-run clock reading and is not.

Cause 2 — fixture aas-predictive-scaling-forecast-lifecycle, step task#10, GetPredictiveScalingForecast, expected 400 / actual 400: `$.Message: value_mismatch (expected 'No predictive scaling policy with the name sim2real-probe-aas-pfnone-816ae4aa found. Verify the policy name and try again.', got 'No predictive scaling policy found for service namespace: ecs, resource ID: service/sim2real-probe-aas-pfcl-a180e342/sim2real-probe-aas-pfsvc-63a89df2, scalable dimension: ecs:service:DesiredCount, policy name: sim2real-probe-aas-pfnone-816ae4aa')`. divergence_key `service=application-autoscaling|GetPredictiveScalingForecast|status=400->400|keys=$.Message`. Fixed text of the required message: "No predictive scaling policy with the name " … " found. Verify the policy name and try again."; the single variable part is the request's PolicyName (here sim2real-probe-aas-pfnone-816ae4aa — a generated probe name, an example of the slot, not part of the template). Status and error code (ValidationException, 400) already match; only the message diverges.

Cause 3 — fixture applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps, step task#5, DescribeScalableTargets, expected 200 / actual 200: `$.ScalableTargets[0].CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1796814427.1876576)`.

Cause 4 — same fixture, step task#6, DescribeScheduledActions, expected 200 / actual 200: `$.ScheduledActions[0].CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1796814427.201883)`.

Source corroboration for causes 1/3/4: the crate's state module mints the modeled timestamp as DateTime::from_secs_f64(duration_since(UNIX_EPOCH).as_secs_f64()) — the full sub-second float of the host clock, with no millisecond truncation — and both the ScalableTarget and ScalingPolicy report builders write CreationTime through it. For cause 2 the handler's policy-absent branch builds its own verbose message while the adjacent not-a-predictive-policy branch already carries AWS's wording.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay the simparity-wire-aws-v1 wire corpus (17 fixtures, 164 steps).
3. Cause 1: fixture aas-predictive-scaling-forecast-lifecycle, step task#8 — call DescribeScalingPolicies for the probe's ECS target and inspect $.ScalingPolicies[0].CreationTime: it is an epoch-seconds number with 7 fractional digits; AWS emits at most 3.
4. Cause 2: same fixture, step task#10 — call GetPredictiveScalingForecast with a PolicyName that names no policy on an existing target. The response is 400 ValidationException, but $.Message is the "No predictive scaling policy found for service namespace: …, resource ID: …, scalable dimension: …, policy name: …" form instead of AWS's "No predictive scaling policy with the name <PolicyName> found. Verify the policy name and try again."
5. Cause 3: fixture applicationautoscaling-scalable-target-and-scheduled-action-epoch-second-timestamps, step task#5 — call DescribeScalableTargets and inspect $.ScalableTargets[0].CreationTime: 7 fractional digits.
6. Cause 4: same fixture, step task#6 — call DescribeScheduledActions and inspect $.ScheduledActions[0].CreationTime: 7 fractional digits.
7. Compare each against the recorded AWS response, which carries epoch seconds at millisecond precision and the single-template policy-name refusal.
