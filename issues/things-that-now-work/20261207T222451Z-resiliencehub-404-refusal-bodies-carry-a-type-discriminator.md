Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-grouping-recommendation-task-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-grouping-recommendation-task-refusals
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Commit: 3fe99137d06e66bb493c1a24dc84c7b0d2a5428a

# resiliencehub 404 refusal bodies carry a __type discriminator that diverges from the recorded wire (2 causes)

> _Note: this issue was identified against the code base at commit `3fe99137d06e66bb493c1a24dc84c7b0d2a5428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceGroupingRecommendationTask (also DescribeApp)

## Description
Two net-new wire causes on the resiliencehub (V1, apiVersion 2020-04-30) refusal path. Both are the SAME fault seen on two operations, so the replay reports them as two clusters and BOTH must be closed before this issue is submitted: the 404 body the emulator serializes carries a `__type` discriminator holding the bare exception shape name, and the recorded AWS body does not carry that value at that path. In both clusters the HTTP status (404) and the error class (ResourceNotFoundException) are CORRECT and the `x-amzn-errortype` header is not flagged — only the body's `$.__type` member diverges. Neither cluster is stub-blocked (stub_path "") and both are reported with empty owned_by.

Cause 1 of 2 — StartResourceGroupingRecommendationTask's 404 refusal body (fixture resiliencehub-grouping-recommendation-task-refusals, step task#2).
AWS: Smithy com.amazonaws.resiliencehub#AwsResilienceHub — sdkId/arnNamespace/endpointPrefix/sigv4Name `resiliencehub`, protocols ["restJson1"], version 2020-04-30. StartResourceGroupingRecommendationTask is POST /start-resource-grouping-recommendation-task, input `appArn` @required (Arn, pattern ^arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):…), modeled errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. ResourceNotFoundException (errorKind client, httpError 404) declares exactly three members: `message` (String500, @length 1..500), `resourceId`, `resourceType`; its doc is "This exception occurs when the specified resource could not be found." For restJson1 the failure's discriminator travels in the `x-amzn-errortype` header and the payload carries the exception's modeled members. The exact recorded form of `$.__type` is recorded behavior only — the fixture records that path as a shaped value it does not assert literally — so what is pinned by the recording is that a bare `ResourceNotFoundException` at `$.__type` is NOT what AWS serialized there. The requirement that IS fixed: status 404, error class ResourceNotFoundException in `x-amzn-errortype`, and a body made of the exception's modeled members, the message being this service's not-found sentence whose only variable part is the `appArn` value taken from the request.
Emulator: answers 404 with a JSON body whose `__type` member is the bare shape name — replay detail `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`, expected_status 404, actual_status 404. This is deliberate in the checkout: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/service/error_type_locator.rs states this service "names its error SHAPE … in BOTH places … with the same bare shape name in each", and src/service.rs therefore takes the framework's restJson1 renderers unchanged (override_protocol returns None). That claim is what the recording contradicts.
Why: a client that discriminates a failure from the body — the documented fallback when the code is not read from the header — reads a discriminator AWS does not serialize in that form, and a strict decoder or a payload-equality assertion against the modeled ResourceNotFoundException shape (which declares only message/resourceId/resourceType) fails. The refusal is therefore not the one AWS puts on the wire even though its status and class are right.
Fix: the restJson1 error-body serialization for this service — the rule NAMED in src/service/error_type_locator.rs and taken unchanged through src/service.rs's override_protocol / override_refusal seams. Read the recorded 404 body for this step and either stop emitting a body `__type` at all (leaving the code in `x-amzn-errortype` and the body to the exception's modeled members — the conclusion the open apigatewayv2 issue 20261206T193822Z-apigatewayv2-tagresource-tag-bound-judgement-diverges-error-body reached for the same protocol, for a different service and so not covering this one), or emit the exact discriminator form the recording carries. Hypothesis: the recorded discriminator is a qualified/decorated form (e.g. `com.amazonaws.resiliencehub#ResourceNotFoundException`) rather than the bare name, which is why the fixture treats it as a shaped value; the fixture is the authority.
Traces: resiliencehub-grouping-recommendation-task-refusals#task#2 (StartResourceGroupingRecommendationTask, 404 vs 404, key $.__type, affected_count 1).

Cause 2 of 2 — DescribeApp's 404 refusal body, the same fault on a second operation (fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10).
AWS: same service and protocol as above. DescribeApp is POST /describe-app, input `appArn` @required (same Arn pattern), output `app` (App) @required, modeled errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. A describe of an application that does not exist (or was deleted, which is what this teardown step reaches) is the 404 ResourceNotFoundException above: the discriminator in `x-amzn-errortype`, the body the exception's modeled members, the message this service's app-not-found sentence with the request's `appArn` as its only variable part. As in Cause 1, the recorded `$.__type` value is recorded behavior only and is not the bare shape name.
Emulator: answers 404 with the same body-level bare discriminator — replay detail `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`, expected_status 404, actual_status 404.
Why: identical to Cause 1 — body-side error discrimination and payload comparison diverge from AWS on every 404 this service renders, not just on the grouping-task path; DescribeApp is the operation clients poll after a delete, so it is the most likely place for a client to read the refusal.
Fix: the SAME component as Cause 1 (this service's restJson1 error-body rendering / error_type_locator rule). Fixing it once should close both clusters; re-replay BOTH steps named here, because the two are reported separately per operation.
Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10 (DescribeApp, 404 vs 404, key $.__type, affected_count 1).

Related but NOT covering: the two open resiliencehubv2 issues (20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length.md and 20261109T124145Z-cloudformation-resiliencehubv2-4-net-new-causes-every-aws.md) are about the V2 endpoint crate, a different service; the apigatewayv2 __type issue above is a different service's serializer.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health 200, data listener accepting), 9 fixtures replayed, 99 steps (87 passed, 12 mismatched, 0 errored, 0 blocked, 8 not_implemented), 3 divergence clusters, score_pct 87.9, bootstrap_signal false. Both clusters below carry stub_path "" and owned_by [].

Cause 1 — fixture resiliencehub-grouping-recommendation-task-refusals, step task#2, service resiliencehub, operation StartResourceGroupingRecommendationTask, verdict mismatch, affected_count 1.
  divergence_key: service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type
  status: expected 404, got 404 (status agrees)
  $.__type: value_mismatch — expected '<shaped-not-asserted>' (the recording asserts no bare shape name at this path), got 'ResourceNotFoundException'
  No other path of the response is flagged, and `$headers.x-amzn-errortype` is NOT flagged — the header-side discriminator agrees, only the body member diverges.
  Smithy: StartResourceGroupingRecommendationTask POST /start-resource-grouping-recommendation-task; ResourceNotFoundException httpError 404 with members message (String500 1..500), resourceId, resourceType; service protocol restJson1.

Cause 2 — fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10, service resiliencehub, operation DescribeApp, verdict mismatch, affected_count 1.
  divergence_key: service=resiliencehub|DescribeApp|status=404->404|keys=$.__type
  status: expected 404, got 404 (status agrees)
  $.__type: value_mismatch — expected '<shaped-not-asserted>', got 'ResourceNotFoundException'
  Smithy: DescribeApp POST /describe-app; same ResourceNotFoundException 404.

In-tree corroboration that the bare body discriminator is intentional and is the thing to change: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/service/error_type_locator.rs lines 3-13 ("in BOTH places … with the same bare shape name in each") and src/service.rs lines 43-48 and 150-157 (override_protocol returns None on that basis).

The appArn in each recorded refusal message is a per-run request value filling the message template; it is not part of the requirement. The requirements here are the 404 status, the ResourceNotFoundException class, and the body members AWS serializes.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). Both clusters appear with stub_path "" and owned_by [] (divergences 2 and 3 of 3).

Cause 1 (StartResourceGroupingRecommendationTask):
  a. Replay fixture resiliencehub-grouping-recommendation-task-refusals step task#2, or by hand: POST /start-resource-grouping-recommendation-task with body {"appArn": "arn:aws:resiliencehub:us-east-1:123456789012:app/<an id no application was created under>"} signed for the resiliencehub signing name.
  b. Read the response status, the x-amzn-errortype header and the JSON body.
     Expected: 404, x-amzn-errortype: ResourceNotFoundException, and a body made only of the exception's modeled members (message, and resourceId/resourceType where serialized) — no bare "__type": "ResourceNotFoundException" member.
     Actual: 404 with the correct header, but the body carries "__type": "ResourceNotFoundException".

Cause 2 (DescribeApp):
  a. Replay the same fixture's step teardown#10, or by hand: create an application, delete it, then POST /describe-app with body {"appArn": "<that appArn>"}.
     Expected: 404 ResourceNotFoundException with the discriminator in x-amzn-errortype and only the exception's modeled members in the body.
     Actual: the same body-level "__type": "ResourceNotFoundException".
  b. Compare both bodies against the recorded bodies for those two steps to pick the exact discriminator form AWS serializes before editing src/service/error_type_locator.rs.
