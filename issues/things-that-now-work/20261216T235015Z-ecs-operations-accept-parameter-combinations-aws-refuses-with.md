Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected ecs-describe-capacity-providers-page-size-bounds ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services ecs-untag-resource-tag-key-edges
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeCapacityProviders|4xx->2xx|$.__type
Issue-Key: ecs|DescribeCapacityProviders|4xx->2xx|$.message
Issue-Key: ecs|DescribeCapacityProviders|4xx->2xx|status
Issue-Key: ecs|DescribeTaskSets|4xx->2xx|$.__type
Issue-Key: ecs|DescribeTaskSets|4xx->2xx|$.message
Issue-Key: ecs|DescribeTaskSets|4xx->2xx|status
Issue-Key: ecs|UntagResource|4xx->2xx|$
Issue-Key: ecs|UntagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECS operations accept parameter combinations AWS refuses with 400

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCapacityProviders

## Description
THREE net-new causes, one shared fault: a request AWS refuses with HTTP 400 is answered 200 with no error envelope at all, so the refusal is simply absent. All three must replay clean before this is closed; the two beyond the representative are in trace_ids.

Cause 1 of 3 — DescribeCapacityProviders accepts capacityProviders and cluster together (fixture ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected, step task#4; the cluster also covers that fixture's task#5 and ecs-describe-capacity-providers-page-size-bounds task#1 and task#2, where maxResults is combined with capacity-provider names).
AWS: Smithy: DescribeCapacityProviders.capacityProviders (StringList), cluster (String) and maxResults (BoxedInteger) are all optional, and the model does not state they are mutually exclusive, so the rule is recorded behavior only. Recorded: HTTP 400, __type 'InvalidParameterException', message 'Cannot specify both capacity providers and cluster in the same request. Provide either capacity provider names or cluster, but not both.' — entirely fixed text.
Emulator: HTTP 200 with a capacity-provider list; __type and message absent.
Why: a client that relies on AWS rejecting the ambiguous combination gets a silently-chosen interpretation instead of an error, so it cannot discover which of the two filters was honoured, and no client-side error path is exercised.
Fix: DescribeCapacityProviders' input validation in the ecs service crate — reject the mutually exclusive parameter combinations before resolving anything.

Cause 2 of 3 — DescribeTaskSets accepts an empty taskSets list (fixture ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services, step task#5; the cluster also covers that fixture's task#7).
AWS: Smithy: DescribeTaskSets.taskSets -> StringList, optional, with no modelled length; the refusal is recorded behavior only. Recorded: HTTP 400, __type 'InvalidParameterException', message 'TaskSets cannot be empty.' — entirely fixed text.
Emulator: HTTP 200 with an empty/derived result; no __type or message.
Why: AWS distinguishes 'omit taskSets to list them all' from 'pass an explicitly empty list', and refuses the latter. A client that passes an empty list because an upstream filter matched nothing is told everything is fine instead of being refused.
Fix: DescribeTaskSets' input validation — an explicitly present but empty taskSets list must raise InvalidParameterException.

Cause 3 of 3 — UntagResource accepts a tag key beginning 'aws:' (fixture ecs-untag-resource-tag-key-edges, step task#4; the cluster also covers that fixture's task#5).
AWS: Smithy: UntagResource.tagKeys is required and the operation models InvalidParameterException (400). The reserved 'aws:' prefix rule is recorded behavior only. Recorded: HTTP 400, body {'__type': 'InvalidParameterException', 'message': 'Tag key must not start with aws:'} — entirely fixed text.
Emulator: HTTP 200 with an empty body '{}'.
Why: AWS reserves the 'aws:' tag namespace and refuses any attempt to touch it. A client that attempts to remove a system tag is told the removal succeeded, so it believes a reserved tag is gone when in AWS the call would have failed.
Fix: UntagResource's tagKeys validation in the ecs service crate — reject reserved-prefix keys before mutating tag state.

## Evidence
Representative — ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected#task#4 (DescribeCapacityProviders), 4 affected steps:
  Expected: HTTP 400, {"__type": "InvalidParameterException", "message": "Cannot specify both capacity providers and cluster in the same request. Provide either capacity provider names or cluster, but not both."}
  Actual:   HTTP 200; replay: 'status: expected 400, got 200 / $.__type: missing (expected InvalidParameterException, got None) / $.message: missing (expected "Cannot specify both capacity providers and cluster...", got None)'.
  Affected: ...#task#4, ...#task#5, ecs-describe-capacity-providers-page-size-bounds#task#1, ecs-describe-capacity-providers-page-size-bounds#task#2.

- ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services#task#5 (DescribeTaskSets, also #task#7):
  Expected: HTTP 400, {"__type": "InvalidParameterException", "message": "TaskSets cannot be empty."}
  Actual:   HTTP 200, no __type/message. Replay: 'status: expected 400, got 200'.

- ecs-untag-resource-tag-key-edges#task#4 (UntagResource, also #task#5):
  Expected: HTTP 400, {"__type": "InvalidParameterException", "message": "Tag key must not start with aws:"}
  Actual:   HTTP 200 with an empty body. Replay: 'status: expected 400, got 200 / $: empty_body (expected {...}, got {})'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected, step task#4: call DescribeCapacityProviders with both capacityProviders and cluster set. The emulator answers 200; AWS answers 400 InvalidParameterException.
4. Fixture ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services, step task#5: call DescribeTaskSets with taskSets explicitly set to []. The emulator answers 200; AWS answers 400 'TaskSets cannot be empty.'
5. Fixture ecs-untag-resource-tag-key-edges, step task#4: call UntagResource with a tagKeys entry beginning 'aws:'. The emulator answers 200 with an empty body; AWS answers 400 'Tag key must not start with aws:'.
