Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected
Issue-Key: config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected|start#10|AssertionError|assert _EVALUATION_ID.fullmatch(evaluation_id), (
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.ec2#AmazonEC2
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# config__ec2: StartResourceEvaluation mints a bare UUID as ResourceEvaluationId instead of AWS's UUID-plus-hex-suffix form

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceEvaluation

## Description
ONE root cause, grounded in the single failing check of service heading `config__ec2`: the identifier StartResourceEvaluation hands back does not have AWS's shape, so the check cannot proceed past the first (positive-control) evaluation.

AWS: StartResourceEvaluation returns a ResourceEvaluationId built as a lowercase UUID followed by a '-' and an 11-character lowercase hex suffix — i.e. matching `[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}-[0-9a-f]{11}` (recorded behavior; Smithy constrains ResourceEvaluationId only as a string @length 1..128, so the composition is the service's). That suffix is part of the identity every later read uses: GetResourceEvaluationSummary(ResourceEvaluationId=...) and the ids ListResourceEvaluations returns under an EvaluationContextIdentifier.
Emulator: returns a bare UUID with no suffix — the replay shows '405f379b-8edd-47d8-9a1f-a11bca4defd1' (36 chars, 5 groups), which does not match the required form.
Why: a client that parses, validates, stores in a fixed-width/typed column, or pattern-matches evaluation ids (the documented form is stable and strictly longer than a UUID) rejects or mis-handles the emulator's id; it also cannot be distinguished from identifiers of other AWS resources that are plain UUIDs. Because the id is the key for the summary and listing reads, every downstream assertion in this flow is blocked by it: the check never reaches the behavior it is really about (an AWS::EC2::Subnet configuration whose MapPublicIpOnLaunch boolean is sent as text must be refused 400 InvalidParameterValueException "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type." and must not be recorded under its context), so that requirement is unverified here too.
Fix: the id minting in the StartResourceEvaluation handler (and whatever state keys the evaluation) — compose the id as `<lowercase uuid>-<11 lowercase hex chars>` and keep GetResourceEvaluationSummary / ListResourceEvaluations keyed by it.

Note: open issue 20261216T061934Z-config-2-net-new-causes-conformance-pack-deployment.md records the same minting fault under service heading `config`. This finding is filed because the suite did not mark this check as owned by it and it is listed under a different service heading; if that issue's fix lands first, re-replaying the check id below should close this one.

Traces (failing check id, as an example): config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false. Service heading `config__ec2`: 0/1 passed.

config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected [mismatch]:
  Setup that SUCCEEDED: CreateVpc 10.42.0.0/16, CreateSubnet 10.42.1.0/24, subnet_available waiter, DescribeSubnets reporting MapPublicIpOnLaunch False.
  Request: StartResourceEvaluation(EvaluationMode='PROACTIVE', EvaluationContext={'EvaluationContextIdentifier': <ctx>}, ResourceDetails={ResourceId: <subnet id>, ResourceType: 'AWS::EC2::Subnet', ResourceConfiguration: <EC2's own description as JSON>, ResourceConfigurationSchemaType: 'CFN_RESOURCE_SCHEMA'})
  File "check_config__ec2_proactive_evaluation_of_live_subnet_with_text_boolean_rejected.py", line 108, in start
  AssertionError: ResourceEvaluationId has an unexpected shape: '405f379b-8edd-47d8-9a1f-a11bca4defd1'
  expected: an id matching [0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}-[0-9a-f]{11} (a lowercase UUID plus an 11-hex-character suffix).
  got:      a bare lowercase UUID.
  Blocked downstream (not reached): GetResourceEvaluationSummary echoing the submitted ResourceId/ResourceConfiguration and EvaluationContext; ListResourceEvaluations listing exactly that id under its context; the same submission with MapPublicIpOnLaunch sent as the JSON text "false" refused ('InvalidParameterValueException', "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type.") with nothing recorded under the bad context; and the restored boolean then being accepted in that context.

The concrete id in the replay is a per-run value; the requirement is the FORM above. Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): StartResourceEvaluation output ResourceEvaluationId targets ResourceEvaluationId, a string @length 1..128 — the model does not pin the composition, so the UUID+suffix form is recorded behavior.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. CreateVpc/CreateSubnet and wait for the subnet to become available; read it with DescribeSubnets.
3. Call StartResourceEvaluation with EvaluationMode='PROACTIVE', an EvaluationContext identifier, and ResourceDetails for ResourceType 'AWS::EC2::Subnet' built from that description with ResourceConfigurationSchemaType 'CFN_RESOURCE_SCHEMA'.
4. Check the returned ResourceEvaluationId against [0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}-[0-9a-f]{11}: it must be a lowercase UUID followed by an 11-hex-character suffix, and GetResourceEvaluationSummary / ListResourceEvaluations must be keyed by exactly that id.
5. Re-replay config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected to confirm the fix (and the schema-mismatch refusal it is blocked from reaching).
