Issue-Source: trace-sweep-divergence
Issue-Trace: autoscalingplans-scaling-plan-name-character-grammar
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscalingplans-scaling-plan-name-character-grammar autoscalingplans-scaling-plan-name-length-bounds
Issue-Shape-Id: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Key: autoscaling-plans|CreateScalingPlan|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Commit: d82ff362113055f3958e327e4f5cd855ba67bdd4

# autoscaling-plans CreateScalingPlan reports a missing-scaling-instruction error instead of the ScalingPlanName constraint violation

> _Note: this issue was identified against the code base at commit `d82ff362113055f3958e327e4f5cd855ba67bdd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
One root cause in the autoscaling-plans service: CreateScalingPlan refuses an invalid request with the right status (HTTP 400) and the right error type (ValidationException), but with the WRONG message — it reports the service-level "at least one scaling instruction" rule instead of the constraint violation on the ScalingPlanName member that AWS reports first. This bundle has 1 cause; it must be closed before submitting.

Cause 1 of 1: ScalingPlanName @length/@pattern validation is not applied, and is not ordered ahead of the service's minimum-scaling-instruction rule.
AWS: Smithy: CreateScalingPlanRequest$ScalingPlanName is required and targets ScalingPlanName with @length min 1 / max 128 and @pattern ^[\p{Print}&&[^|:/]]+$ (doc: "The name of the scaling plan. Names cannot contain vertical bars, colons, or forward slashes."); CreateScalingPlanRequest$ScalingInstructions is required and targets the ScalingInstructions list; the modeled error is ValidationException (errorKind client, httpError 400, awsQueryError code ValidationException, single member Message). Protocol-level member constraints are evaluated BEFORE any service-level semantic rule, so when a request carries BOTH a ScalingPlanName that violates @pattern or @length AND a ScalingInstructions list the service would separately reject, AWS answers HTTP 400 / __type ValidationException with the standard constraint-violation envelope for the name member: "1 validation error detected: Value '<submitted ScalingPlanName>' at 'scalingPlanName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{Print}&&[^|:/]]+" for a pattern violation, and the same envelope ending "Member must have length greater than or equal to 1" / "Member must have length less than or equal to 128" for a length violation. The fixed text is the whole envelope — "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: ", and the trailing constraint sentence — and the variable parts are the value taken verbatim from the request, the lowerCamel member path built from the request ('scalingPlanName'), and the pattern/bound taken from the model. Note \p{Print} is the ASCII printable class, so a non-ASCII letter such as 'é' fails the pattern.
Emulator: answers HTTP 400 with __type ValidationException but message 'Must provide at least 1 scaling instruction' — it never evaluates the ScalingPlanName constraints, and reaches its own instruction-count check first, so the member the client actually got wrong is never named and the member path, the offending value and the violated constraint are all absent from the response.
Why: a client cannot tell which input it must fix. The error it receives points at ScalingInstructions, so a caller (or an SDK/CLI user, or any retry logic that parses the validation envelope for the member path) corrects the instruction list, resubmits, and is refused again for the same unreported reason; and because the constraint envelope is machine-parsed for the member name and the constraint text, a name that AWS would never admit is reported as a structurally unrelated fault.
Fix: the request-validation layer for CreateScalingPlan (the operation handler's input validation, services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/src/ops/create_scaling_plan.rs and the shared member checks it calls) must apply the modeled @length and @pattern of ScalingPlanName and emit the standard constraint-violation envelope, and must run every modeled member check before the service-level "at least 1 scaling instruction" rule so that precedence matches AWS.
Traces: autoscalingplans-scaling-plan-name-character-grammar#task#4 (pattern violation on 'é') and the same cluster's autoscalingplans-scaling-plan-name-length-bounds#task#3 (length bound) — both HTTP 400 with the wrong message.

Related open issue that does NOT cover this: 20261229T160116Z-autoscaling-plans-accepts-input-aws-refuses-unenforced-character.md concerns requests ACCEPTED with HTTP 200 that AWS refuses (CloudFormationStackARN/TagFilter.Key/ResourceId character classes, ScalingPlanNames on DescribeScalingPlans, and the unsupported-dimension customized-metric rule); this cluster is a correctly refused request carrying the wrong message on a different member of a different operation, and the replay reports no owner for it.

## Evidence
Trace set simparity-wire-aws-v1, service autoscaling-plans (22 fixtures replayed, 127/144 steps passed, 17 mismatched). Cluster divergence_key: autoscaling-plans|CreateScalingPlan|status=400->400|keys=$.message. No stub_path and no owned_by on this cluster.

Representative — fixture autoscalingplans-scaling-plan-name-character-grammar, step task#4 (CreateScalingPlan):
  expected status 400, actual 400 (status and __type 'ValidationException' both match);
  $.message: value_mismatch — expected "1 validation error detected: Value 'sim2real-probe-asp-gram-fc9612df-é' at 'scalingPlanName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{Print}&&[^|:/]]+", got 'Must provide at least 1 scaling instruction'.
  (The quoted plan name is one run's generated value filling the template's value slot; the requirement is the envelope plus the request's own ScalingPlanName, member path 'scalingPlanName' and the modeled pattern.)

Same cluster — fixture autoscalingplans-scaling-plan-name-length-bounds, step task#3 (CreateScalingPlan): identical shape of divergence, the expected message carrying the @length constraint sentence for 'scalingPlanName' in place of the pattern sentence, actual message again 'Must provide at least 1 scaling instruction'.

Model evidence (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/smithy-model/com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice.json): ScalingPlanName -> string @length {min 1, max 128} @pattern ^[\p{Print}&&[^|:/]]+$; CreateScalingPlanRequest$ScalingPlanName required; CreateScalingPlanRequest$ScalingInstructions required -> ScalingInstructions list; ValidationException errorKind client / httpError 400 / awsQueryError ValidationException, member Message -> ErrorMessage.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus), or drive the step below by hand against the autoscaling-plans endpoint.
2. Call CreateScalingPlan with a ScalingPlanName that violates the modeled pattern — any name containing a non-ASCII character, e.g. '<prefix>-é' (fixture autoscalingplans-scaling-plan-name-character-grammar, task#4) — in a request whose ScalingInstructions list the emulator would also reject.
3. Observe HTTP 400 with __type 'ValidationException' and message 'Must provide at least 1 scaling instruction'; AWS answers HTTP 400 / ValidationException with "1 validation error detected: Value '<the submitted name>' at 'scalingPlanName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{Print}&&[^|:/]]+".
4. Repeat with a ScalingPlanName outside the @length 1..128 bound (fixture autoscalingplans-scaling-plan-name-length-bounds, task#3): the emulator returns the same instruction-count message instead of the 'scalingPlanName' length-constraint envelope.
