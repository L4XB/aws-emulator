Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish resiliencehub-grouping-recommendation-task-refusals resiliencehub-metrics-export-request-validation
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeMetricsExport|4xx->4xx|$.__type
Issue-Commit: 0b28acc5d670b39adb9a0a35191da67f5d287ad8

# resiliencehub response bodies diverge from recorded AWS: errors omit __type, resolutionId wrong form

> _Note: this issue was identified against the code base at commit `0b28acc5d670b39adb9a0a35191da67f5d287ad8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
Four net-new wire divergences of the resiliencehub service (AwsResilienceHub, api version 2020-04-30, protocol restJson1), all of them in what the RESPONSE BODY carries: the server-generated resolution handle has the wrong lexical form, and every modelled error body is served without the `__type` discriminator the recordings carry. There are 4 causes in this bundle and all 4 must be closed before it is submitted.

Cause 1 of 4: ResolveAppVersionResources answers a `resolutionId` whose form does not match the recorded one (fixture resiliencehub-app-version-draft-composition, step task#12; the same cluster also covers resiliencehub-app-version-publish#task#6).
AWS: recorded behavior only — Smithy constrains this member by LENGTH alone (ResolveAppVersionResourcesResponse.resolutionId -> String255, @length min 1 max 255, required; documentation: "The identifier for a specific resolution."), so the model states no pattern and the requirement here is the shape the recording carries. The recorded 200 response carries a `resolutionId` whose exact value is per-run and therefore NOT asserted by the fixture (expected '<shaped-not-asserted>'), but its SHAPE is, and the recorded shape is not a hyphenated 8-4-4-4-12 UUID. Hypothesis: AWS hands out a compact opaque handle (an unhyphenated hex/alphanumeric token) for a resolution rather than a canonical UUID; what is certain from the replay is only that a hyphenated v4 UUID is not the recorded form.
Emulator: the handle is minted as `::uuid::Uuid::new_v4().hyphenated().to_string()`, so the step answers status 200 with `$.resolutionId` = e.g. 'ea5b03ee-da2e-4681-87fd-c5d17bb16cc2' (that literal value is one run's output, not a requirement) and the replay reports `$.resolutionId: value_mismatch`. Every other member of the response (appArn, appVersion, status) matched.
Why: a client that stores, logs or round-trips the resolution handle — and any test or fixture that asserts the form of an AWS Resilience Hub resolution id, or sizes a column/field for it — sees a token of a different class and length here than AWS issues, so code validated against the emulator can accept or reject handles the real service never produces, and recorded-vs-replayed comparisons of this operation never match.
Fix: the state layer that mints the handle — `mint_resolution_id` in services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs (the minter `ResourceResolution::started_at` calls) — must mint a handle in the form the recordings carry; it must stay opaque, unique and non-ordering, which is independent of its lexical shape. The handle is also echoed by DescribeAppVersionResourcesResolutionStatus and the resolution-scoped listings, so correcting the minter corrects every reader.
Traces: resiliencehub-app-version-draft-composition#task#12 (representative), resiliencehub-app-version-publish#task#6.

Cause 2 of 4: StartResourceGroupingRecommendationTask's 404 body omits `__type` (fixture resiliencehub-grouping-recommendation-task-refusals, step task#2).
AWS: recorded behavior only for the discriminator's presence; the status and shape are modelled (StartResourceGroupingRecommendationTask errors include ResourceNotFoundException, @error client, @httpError 404, documented "This exception occurs when the specified resource could not be found"). The recorded 404 response body carries a `__type` member alongside `message`; the fixture asserts its presence and shape, not its per-run text (expected '<shaped-not-asserted>'). `__type` names the error SHAPE, the same token the response's `x-amzn-errortype` header carries — the fixed part of the value is the exception shape name `ResourceNotFoundException` and there are no request- or state-derived parts in it. Hypothesis: AWS spells it as the bare shape name rather than the namespaced `com.amazonaws.resiliencehub#ResourceNotFoundException`; the recording decides which, and the replayed body must carry whichever it holds.
Emulator: answers status 404 (correct) with a body holding only the error shape's modelled members — `$.message` matched, and `$.__type` is `missing (expected '<shaped-not-asserted>', got None)`. The omission is DELIBERATE and service-wide, not accidental: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/service.rs `override_protocol` hands the dispatch walk `ServedErrorBodyRestJson` and wraps the generated definition in `ServedErrorBodyDefinition` precisely to strip the discriminator the shared renderer writes (see src/service/rest_json_error_body.rs, which states the rule, and services/common/src/rest_json_error_body.rs which implements it). The shared framework renderer vendor/smithy-schema-server/src/rest_json.rs `serialize_error` already emits `__type` first in the envelope; this service removes it again.
Why: a client that reads the error code out of the body — older SDKs and SDK versions that prefer the body discriminator, botocore-style parsers that fall back to `__type`, and any tooling that logs, compares or round-trips the raw error document — cannot identify the exception class from the emulator's answer, so a refusal that is a typed ResourceNotFoundException against AWS degrades to an unclassified/unknown error here, and retry, branch and assertion logic keyed on the error class behaves differently against the emulator than against the service.
Why the premise is wrong, not just the output: the stripping rests on the claim that a restJson1 error body carries no discriminator because the shape travels in `x-amzn-errortype`. The recordings of this service show AWS sends BOTH, so for resiliencehub the body must carry `__type` as well as the header.
Fix: this service's error-body seams — `override_protocol` and the `ServedErrorBodyDefinition` wrapper in services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/service.rs, with the rule documented in src/service/rest_json_error_body.rs — must stop removing the discriminator for this service, letting the shared restJson1 error serializer's `__type` through on every modelled failure a handler raises (and on the definition's own rendered failures), while leaving the status, the `x-amzn-errortype` header and the success path exactly as they are. The shared helper under services/common is held by other services, so scope the change to this service rather than changing the shared rule for services whose own recordings have not been checked.
Traces: resiliencehub-grouping-recommendation-task-refusals#task#2.

Cause 3 of 4: DescribeApp's 404 body omits `__type` (fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10).
AWS: recorded behavior only for the discriminator's presence; DescribeApp models ResourceNotFoundException (@error client, @httpError 404). The recorded 404 body carries `__type` beside `message`, shape-asserted and value-not-asserted, naming the exception shape (fixed text `ResourceNotFoundException`; no request- or state-derived parts).
Emulator: status 404 matches and `$.message` matches, `$.__type: missing (expected '<shaped-not-asserted>', got None)` — the same deliberate stripping as Cause 2, reached on the read-after-delete path.
Why: the same client-visible consequence as Cause 2 — a deleted application's lookup is an unclassifiable error for any client that resolves the exception from the body.
Fix: same component as Cause 2 (this service's error-body seams in src/service.rs / src/service/rest_json_error_body.rs); no DescribeApp-specific change is needed once the discriminator is no longer removed.
Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10.

Cause 4 of 4: DescribeMetricsExport's 404 body omits `__type` (fixture resiliencehub-metrics-export-request-validation, step task#3).
AWS: recorded behavior only for the discriminator's presence; DescribeMetricsExport models ResourceNotFoundException (@error client, @httpError 404) for a `metricsExportId` (String255, @length 1..255, required) that names no export. The recorded 404 body carries `__type` beside `message`, shape-asserted, naming the exception shape.
Emulator: status 404 matches and `$.message` matches, `$.__type: missing (expected '<shaped-not-asserted>', got None)`.
Why: same as Causes 2 and 3 — a client cannot tell a missing metrics export from any other 4xx out of the body document it is handed.
Fix: same component as Cause 2 (this service's error-body seams).
Traces: resiliencehub-metrics-export-request-validation#task#3.

Note on already-open issues: the two open issues naming resiliencehub (20261109T124145Z-cloudformation-resiliencehubv2-4-net-new-causes-every-aws.md and 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length.md) are about cloudformation and resiliencehubv2, a different service and different faults; neither covers any cause above. No divergence in this bundle was reported with a `stub_path` or an `owned_by` owner.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 99 steps, 86 passed, score 86.9%). The 4 resiliencehub divergence clusters:

1) service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId — fixture resiliencehub-app-version-draft-composition, step task#12, verdict mismatch, expected_status 200, actual_status 200. detail: "$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'ea5b03ee-da2e-4681-87fd-c5d17bb16cc2')". affected_count 2: resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6.
   Expected: a `resolutionId` of the form the recording carries (value per-run, shape asserted; not a hyphenated 8-4-4-4-12 UUID).
   Actual: a hyphenated version-4 UUID, minted by `mint_resolution_id()` = `::uuid::Uuid::new_v4().hyphenated().to_string()` (services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs, lines ~1535-1556), used by `ResourceResolution::started_at` (same file, ~line 478) and returned by the handler at src/ops/resolve_app_version_resources.rs:199.

2) service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type — fixture resiliencehub-grouping-recommendation-task-refusals, step task#2, verdict mismatch, expected_status 404, actual_status 404. detail: "$.__type: missing (expected '<shaped-not-asserted>', got None)".
   Expected: a 404 ResourceNotFoundException body carrying `__type` (the error shape name) alongside `message`.
   Actual: 404 with the modelled members only — `message` present and matching, `__type` absent. The handler raises the modelled error at src/ops/start_resource_grouping_recommendation_task.rs:187-189/233-242; the shared renderer vendor/smithy-schema-server/src/rest_json.rs `serialize_error` writes `__type` first (line ~368, "JSON error envelope: {\"__type\":\"<Code>\", ...body members}"), and this service removes it again via `override_protocol` -> `ServedErrorBodyRestJson` and `ServedErrorBodyDefinition` (src/service.rs:107-124 and 165-176; rule stated in src/service/rest_json_error_body.rs:1-48, implementation services/common/src/rest_json_error_body.rs:1-65).

3) service=resiliencehub|DescribeApp|status=404->404|keys=$.__type — fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10, verdict mismatch, expected_status 404, actual_status 404. detail: "$.__type: missing (expected '<shaped-not-asserted>', got None)". Same expected-vs-actual as (2).

4) service=resiliencehub|DescribeMetricsExport|status=404->404|keys=$.__type — fixture resiliencehub-metrics-export-request-validation, step task#3, verdict mismatch, expected_status 404, actual_status 404. detail: "$.__type: missing (expected '<shaped-not-asserted>', got None)". Same expected-vs-actual as (2).

Model evidence (smithy_query on services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json): service AwsResilienceHub, sdkId resiliencehub, version 2020-04-30, protocols [restJson1]; ResolveAppVersionResources output resolutionId -> String255 @length 1..255 required, doc "The identifier for a specific resolution." (no @pattern); ResolveAppVersionResources / StartResourceGroupingRecommendationTask / DescribeApp / DescribeMetricsExport all declare ResourceNotFoundException with httpError 404.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout; boot it (the data listener answered /__admin/health 200 during this run).
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture resiliencehub-app-version-draft-composition up to step task#12 (CreateApp -> compose the draft app version -> POST /resolve-app-version-resources with that appArn and appVersion). The call answers 200; compare `$.resolutionId` in the body against the recorded response's form — the emulator returns a hyphenated 8-4-4-4-12 UUID where the recording carries a token of a different shape. Fixture resiliencehub-app-version-publish step task#6 reproduces the same cluster.
4. Cause 2: replay fixture resiliencehub-grouping-recommendation-task-refusals to step task#2 (POST /start-resource-grouping-recommendation-task naming an appArn this emulator holds no application for). The answer is 404 with the right `message`; the body has no `__type` member, while the recorded 404 body has one. The `x-amzn-errortype: ResourceNotFoundException` header IS present, which is what makes the body-only omission easy to miss.
5. Cause 3: in the same fixture, run to step teardown#10 (DeleteApp, then POST /describe-app for the deleted appArn): 404, `message` matches, `__type` absent.
6. Cause 4: replay fixture resiliencehub-metrics-export-request-validation to step task#3 (POST /describe-metrics-export with a metricsExportId that names no export): 404, `message` matches, `__type` absent.
7. After fixing, re-replay all four bindings: resiliencehub-app-version-draft-composition#task#12, resiliencehub-grouping-recommendation-task-refusals#task#2, resiliencehub-grouping-recommendation-task-refusals#teardown#10 and resiliencehub-metrics-export-request-validation#task#3.
