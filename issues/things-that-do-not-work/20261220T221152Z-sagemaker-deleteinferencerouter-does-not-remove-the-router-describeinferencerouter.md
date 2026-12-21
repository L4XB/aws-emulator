Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-router-create-describe-list-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-router-create-describe-list-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeInferenceRouter|4xx->2xx|$
Issue-Key: sagemaker|DescribeInferenceRouter|4xx->2xx|$.Message
Issue-Key: sagemaker|DescribeInferenceRouter|4xx->2xx|$.__type
Issue-Key: sagemaker|DescribeInferenceRouter|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: f35c25bdca6e48b77357c891f1e59d2ac248aa67

# SageMaker DeleteInferenceRouter does not remove the router: DescribeInferenceRouter still answers 200 InService

> _Note: this issue was identified against the code base at commit `f35c25bdca6e48b77357c891f1e59d2ac248aa67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInferenceRouter

## Description
Cause 1 of 1: a deleted inference router is never removed from emulator state, so the resource stays describable forever (fixture sagemaker-inference-router-create-describe-list-delete, step task#6).

AWS: DeleteInferenceRouter is idempotent and deletes the named router; once deletion completes, DescribeInferenceRouter for that name no longer resolves and the service answers its modeled client error ResourceNotFound with HTTP 400 (Smithy: DeleteInferenceRouter input InferenceRouterName @required, errors ConflictException + ResourceNotFound; DescribeInferenceRouter errors ResourceNotFound, httpError 400). The recorded response for the post-delete describe is HTTP 400 with __type 'ResourceNotFound' and a Message of the form "No inference router named <InferenceRouterName> exists." — the fixed text is "No inference router named " ... " exists." and the only variable part is the InferenceRouterName taken verbatim from the request (in the recording, sim2real-probe-sagemaker-ir-e83073c7).

Emulator: the preceding DeleteInferenceRouter call succeeds, but the router is left in state. DescribeInferenceRouter answers HTTP 200 with the full, still-live resource — InferenceRouterName, InferenceRouterArn, RoutingTargets, Status 'InService', CreationTime and LastModifiedTime — and no __type/Message at all. The replay harness polled the describe for the deleted name until it capped at 60s (7 attempts) and the status never became an error: "poll: error code None not in ['ResourceNotFound'] after 7 attempt(s)". So the deletion is acknowledged but not applied, and the router does not even transition to a terminal/Deleting status.

Why: a client that deletes an inference router and then polls DescribeInferenceRouter to confirm the deletion never observes it. Against AWS the poll ends in ResourceNotFound; against the emulator it loops until the client's own timeout, and any teardown/create-after-delete sequence sees the old router still InService (and a re-create of the same name would be refused as already existing). Resource-cleanup logic, CloudFormation-style delete waiters and test fixtures that depend on deletion being observable all hang or report the resource as live.

Fix: the DeleteInferenceRouter handler and the inference-router state store in the SageMaker service crate — the delete must actually remove the router record (and the describe path must then raise ResourceNotFound/400 for an unknown name instead of returning the stale record). DescribeInferenceRouter's not-found path needs to exist and emit __type 'ResourceNotFound' with the message template above.

Related open issues do NOT cover this: 20261220T161122Z-sagemaker-refusal-messages-diverge-from-aws-wording-createinferencerouter.md covers CreateInferenceRouter's already-exists wording, 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md covers a NotImplemented CreateInferenceRouter, and 20261220T194001Z-sagemaker-invokeinferencerouter-never-reaches-its-inservice-destination-endpoint.md covers invoke routing. None of them concerns delete not taking effect.

## Evidence
Fixture sagemaker-inference-router-create-describe-list-delete, step task#6 (DescribeInferenceRouter, after the router was deleted):
Expected: HTTP 400, body {"__type": "ResourceNotFound", "Message": "No inference router named sim2real-probe-sagemaker-ir-e83073c7 exists."}
Actual:   HTTP 200, body {"InferenceRouterName": "sim2real-probe-sagemaker-ir-e83073c7", "InferenceRouterArn": "arn:aws:sagemaker:us-west-2:000000000000:inference-router/sim2real-probe-sagemaker-ir-e83073c7", "RoutingTargets": [{"Name": "primary", "Destinations": [{"ResourceArn": "...:endpoint/sim2real-probe-sagemaker-noep-5c37d2ea", "RoutingStatus": "Unroutable"}], "RoutingPreference": "LocalRegionFirst"}], "Status": "InService", "CreationTime": ..., "LastModifiedTime": ...}
Diverging keys: status (400 -> 200), $.__type missing, $.Message missing.
Harness note: "poll capped at 60s" / "poll: error code None not in ['ResourceNotFound'] after 7 attempt(s)" — the resource never stops resolving.
(ARN, account, region, generated router/endpoint names and timestamps above are this recording's values; the requirement is the 400 + ResourceNotFound + message template, not these literals.)

## Steps to Reproduce
1. Replay fixture sagemaker-inference-router-create-describe-list-delete against the emulator.
2. Steps task#1-task#5 create the inference router (CreateInferenceRouter), describe/list it, then DeleteInferenceRouter it — delete returns success.
3. Step task#6 calls DescribeInferenceRouter with the same InferenceRouterName and polls for the deletion to be observable.
4. Observe HTTP 200 with the still-InService router instead of HTTP 400 / __type ResourceNotFound / Message "No inference router named <name> exists."; the poll caps out at 60s after 7 attempts.
