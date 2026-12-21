Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-unknown-node-not-found sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-unknown-node-not-found|run#34|AssertionError|assert bogus_message == expected_bogus, f"expected message {expected_bogus!r}, got {bogus_message!r}"
Issue-Key: sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token|run#5|AssertionError|code == "ResourceNotFound"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# sagemaker: two not-found refusal messages diverge from AWS's wording — the HyperPod cluster-not-found sentence now carries a 'ClusterNotExistsException: ' prefix this check does not expect, and GetModelMonitorConfig words its miss as "ModelMonitorConfig '<arn>' does not exist." instead of "Config [<arn>] does not exist"

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
2 net-new causes, both on service sagemaker, both message-wording divergences on a ResourceNotFound refusal whose status (400) and error code the emulator already gets right.

Cause 1 of 2: the HyperPod cluster-not-found sentence AttachClusterNodeVolume returns for an ARN naming a cluster the account does not hold is emitted as 'ClusterNotExistsException: Specified cluster not found', where this check records AWS answering the bare sentence 'Specified cluster not found'.
AWS: Smithy declares AttachClusterNodeVolume with exactly one modeled error, ResourceNotFound (errorKind client, httpError 400), ClusterArn constrained to ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$, NodeId to ^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$. The model states no message text, so the wording is recorded behavior only: this recording shows HTTP 400 / code ResourceNotFound / message 'Specified cluster not found' for the unknown-cluster arm, and 'Specified cluster node not found' for the unknown-node arm of a cluster that does exist. Both sentences are entirely fixed text — nothing from the request (no ARN, no node id, no volume id) is interpolated — and the check's point is only that the two arms must not collapse to one answer.
Emulator: HTTP 400 and code ResourceNotFound are correct; the message is 'ClusterNotExistsException: Specified cluster not found' — the recorded sentence with an error-class token prepended. The node arm already matches AWS exactly.
IMPORTANT for the fixer: open issue 20261215T045742Z-sagemaker-the-hyperpod-cluster-not-found-refusal-for.md asserts the OPPOSITE for the same operation and the same ARN-addressed condition (it requires the 'ClusterNotExistsException: ' prefix, grounded in sagemaker.attach-cluster-node-volume-cluster-not-found and sagemaker.attach-cluster-node-volume-missing-node-not-found, which now pass). The emulator currently satisfies that issue and fails this check, so the two expectations cannot both be met by one unconditional constant: reconcile all three checks together and make the prefix conditional on whatever actually distinguishes them, rather than flipping the shared constant back and forth. Do not close this issue by re-breaking the two checks that issue names.
Why: callers discriminate the two ResourceNotFound conditions of one HyperPod request — an unknown cluster versus an unknown node inside a real cluster — by the message alone, because the code is identical. Code that matches AWS's recorded sentence exactly (equality, or a dictionary of known refusal sentences) sees no match against a prefixed message and degrades the refusal to an unclassified not-found.
Fix: the shared cluster-not-found wording helper in this service's state slice (crate::state::cluster_not_found and the CLUSTER_NOT_FOUND constant) which every cluster reader, delete, node-inventory, node-batch and node-volume operation routes through; the node-not-found constant and the 400/ResourceNotFound classification are unchanged.
Traces: sagemaker.attach-cluster-node-volume-unknown-node-not-found (the assertion that fails is the discriminating control on a bogus ClusterArn; the unknown-node assertions in the same check pass).

Cause 2 of 2: GetModelMonitorConfig's not-found refusal for a configuration that was never created is worded "ModelMonitorConfig '<arn>' does not exist." instead of AWS's "Config [<arn>] does not exist".
AWS: Smithy declares GetModelMonitorConfig readonly with exactly one modeled error, ResourceNotFound (client, httpError 400), and ModelMonitorConfigNameOrArn required, length 1..2048, pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:model-monitor-config/\S+|[a-zA-Z][a-zA-Z0-9-_]{0,127})$. The message text is recorded behavior only: HTTP 400, code ResourceNotFound, Message 'Config [<modelMonitorConfigArn>] does not exist'. Fixed text: 'Config [' and '] does not exist' (no trailing full stop); the single variable part is <modelMonitorConfigArn>, the full model-monitor-config ARN the request's name or ARN resolves to in the caller's account and region.
Emulator: HTTP 400 and code ResourceNotFound are correct, but the message is "ModelMonitorConfig 'arn:aws:sagemaker:<region>:<account>:model-monitor-config/<name>' does not exist." — the resource type is spelled out instead of 'Config', the ARN is quoted with apostrophes instead of bracketed, and a full stop is appended.
Why: a client that branches on the refusal sentence (or asserts it in a contract/golden test) cannot recognise the miss; the same check then never reaches the behaviour it is really about — that ListModelMonitorExecutions for that same never-created configuration must still answer an empty, final page, by name and by ARN, with and without a NextToken it never issued.
Fix: the GetModelMonitorConfig handler's not-found path in the sagemaker service (the message built next to its ResourceNotFound raise), so it emits AWS's template with the resolved ARN interpolated. Note that open issue 20261220T005958Z-sagemaker-model-monitor-config-create-get-skip-validation.md (a wire issue, keyed on fixture sagemaker-model-monitor-config-executions-listing) already names this exact sentence in its Cause 3; that cause's "answers 200 instead of 400" half is evidently addressed — the refusal is now made — but the wording half is not, and the behavioral check above is not carried by any open issue's replay keys. Fixing one should fix the other; do not treat them as independent wordings.
Traces: sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token.

## Evidence
Cause 1 — AttachClusterNodeVolume with ClusterArn naming a cluster the account does not hold (NodeId well formed, VolumeId an existing EBS volume):
  Expected (recorded AWS): HTTP 400, Error.Code 'ResourceNotFound', Error.Message 'Specified cluster not found' (all fixed text), and distinct from the node arm's 'Specified cluster node not found'.
  Actual (emulator): HTTP 400, Error.Code 'ResourceNotFound' (correct), Error.Message 'ClusterNotExistsException: Specified cluster not found'.
  Replay assertion: sagemaker.attach-cluster-node-volume-unknown-node-not-found,
    check_sagemaker_attach_cluster_node_volume_unknown_node_not_found.py:121
    AssertionError: expected message 'Specified cluster not found', got 'ClusterNotExistsException: Specified cluster not found'
  (Within the same check, the unknown-NodeId arm on a real cluster — AttachClusterNodeVolume and DescribeClusterNode both answering ResourceNotFound 'Specified cluster node not found' — passed, as did the untouched-volume and DescribeCluster positive controls.)
  Conflicting expectation to reconcile: open issue 20261215T045742Z requires the prefixed form for sagemaker.attach-cluster-node-volume-cluster-not-found and sagemaker.attach-cluster-node-volume-missing-node-not-found (both currently passing).

Cause 2 — GetModelMonitorConfig(ModelMonitorConfigNameOrArn=<name never created>):
  Expected (recorded AWS): HTTP 400, Error.Code 'ResourceNotFound', Error.Message 'Config [<arn>] does not exist' — fixed text 'Config [' … '] does not exist', variable part the resolved arn:aws:sagemaker:<region>:<account>:model-monitor-config/<name>.
  Actual (emulator): HTTP 400, Error.Code 'ResourceNotFound' (correct), Error.Message "ModelMonitorConfig 'arn:aws:sagemaker:<region>:<account>:model-monitor-config/<name>' does not exist."
  Replay assertion: sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token,
    check_sagemaker_list_model_monitor_executions_of_unknown_config_ignores_unissued_next_token.py:45
    AssertionError: reading a configuration that was never created gave ('ResourceNotFound', "ModelMonitorConfig 'arn:aws:sagemaker:us-west-2:000000000000:model-monitor-config/sim2real-mmx-d2392ec36104' does not exist.")
  (The region, account and generated config name in that line are per-run values filling the template, not requirements.)

Model grounding (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json):
  AttachClusterNodeVolume: sole error ResourceNotFound (client, 400); ClusterArn pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$.
  GetModelMonitorConfig: readonly, sole error ResourceNotFound (client, 400); ModelMonitorConfigNameOrArn required, 1..2048, name-or-ARN pattern as above.

## Steps to Reproduce
Cause 1:
1. git_clone(), boot the emulator, point botocore sagemaker/ec2/sts clients at it.
2. Create a minimal one-instance-group HyperPod cluster (Slurm Controller) with a role trusting sagemaker.amazonaws.com, and a 1 GiB gp3 EBS volume in the first AZ.
3. Build an ARN for a cluster that was never created: f"arn:aws:sagemaker:{region}:{account}:cluster/{uuid4().hex[:12]}".
4. sagemaker.attach_cluster_node_volume(ClusterArn=<that bogus arn>, NodeId='i-00000000', VolumeId=<the volume>). Observe Error.Code 'ResourceNotFound' (correct) and Error.Message 'ClusterNotExistsException: Specified cluster not found'; this check records AWS as 'Specified cluster not found'.
5. For contrast, the same call against the REAL cluster's ARN with the same unknown NodeId returns 'Specified cluster node not found' — already correct — so the two arms must stay distinct however the prefix question is resolved.
6. Re-replay sagemaker.attach-cluster-node-volume-unknown-node-not-found AND the two checks named in issue 20261215T045742Z; all three must pass together.

Cause 2:
1. With the emulator booted, call sagemaker.get_model_monitor_config(ModelMonitorConfigNameOrArn='<a name never created>').
2. Observe HTTP 400 / ResourceNotFound with Message "ModelMonitorConfig '<arn>' does not exist."; AWS answers 'Config [<arn>] does not exist'.
3. Repeat with the full model-monitor-config ARN form; the same sentence must be produced, with the resolved ARN interpolated.
4. Re-replay sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token to confirm the fix (and that ListModelMonitorExecutions for that config still answers an empty final page by name and by ARN, with and without a made-up NextToken).
