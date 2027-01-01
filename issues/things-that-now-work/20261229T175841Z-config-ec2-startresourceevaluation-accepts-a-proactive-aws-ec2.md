Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__ec2.proactive-evaluation-of-raw-describe-subnets-output-rejected
Issue-Key: config__ec2.proactive-evaluation-of-raw-describe-subnets-output-rejected|_refused#26|AssertionError|raise AssertionError(f"the evaluation was started: {answer!r}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.ec2#AmazonEC2
Issue-Commit: 659f070a46b4938e8a0c6cfc706d1ea5edd6d006

# config__ec2: StartResourceEvaluation accepts a PROACTIVE AWS::EC2::Subnet configuration carrying describe-only fields instead of refusing it with InvalidParameterValueException for not matching the CloudFormation schema

> _Note: this issue was identified against the code base at commit `659f070a46b4938e8a0c6cfc706d1ea5edd6d006`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceEvaluation

## Description
ONE net-new root cause in the Config (StarlingDoveService) emulator, grounded in a failing behavioral check that is marked neither ALREADY FILED nor OWNED by an open issue. ONE CAUSE must be closed before submitting.

Cause 1 of 1: StartResourceEvaluation does not validate ResourceDetails.ResourceConfiguration against the CloudFormation resource schema named by ResourceType, so a configuration containing properties the schema does not declare is accepted and an evaluation is started.
AWS: Smithy — StartResourceEvaluation(ResourceDetails required: ResourceId, ResourceType, ResourceConfiguration all required, ResourceConfigurationSchemaType enum CFN_RESOURCE_SCHEMA) models InvalidParameterValueException (errorKind client, httpError 400, 'One or more of the specified parameters are not valid'). ResourceConfigurationSchemaType's own documentation states the configuration is read as the resource's CloudFormation 'Resource type schema'. Recorded behavior: with ResourceConfigurationSchemaType=CFN_RESOURCE_SCHEMA and ResourceType=AWS::EC2::Subnet, a configuration holding only schema properties (VpcId, CidrBlock, AvailabilityZone, MapPublicIpOnLaunch) is accepted and echoed back verbatim by GetResourceEvaluationSummary; a configuration that ALSO carries any DescribeSubnets-only field — State, AvailableIpAddressCount, DefaultForAz, SubnetArn or OwnerId, each one alone being enough — is refused with code InvalidParameterValueException and the message 'The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type.' In that message everything is fixed text except the resource type, which is the request's ResourceDetails.ResourceType. A refused request starts nothing: ListResourceEvaluations filtered on the EvaluationContextIdentifier used for the refused calls returns an empty list.
Emulator: the raw DescribeSubnets-shaped configuration is ACCEPTED — StartResourceEvaluation answers 200 with a ResourceEvaluationId (e.g. '…-f57cf05d46e'), and the same happens for each describe-only field sent alone beside the schema properties. No schema check is performed at all, and the evaluations are then recorded under the context the recording leaves empty.
Why: proactive evaluation exists so a caller can pre-flight a resource configuration before creating it. A client that feeds its own (or a describe-API-shaped) document and relies on the 400 to learn the document is not schema-shaped instead gets an evaluation id and a verdict computed over a configuration AWS would never have evaluated — a false 'pre-flight passed'. Code branching on InvalidParameterValueException to re-shape the payload never takes that branch, and the caller's evaluation-context listing is polluted with evaluations AWS never created.
Fix: the validation in the operation's handler in the configservice crate (src/ops/start_resource_evaluation.rs): when ResourceConfigurationSchemaType is CFN_RESOURCE_SCHEMA, the parsed ResourceConfiguration must be checked against the CloudFormation resource-type schema for ResourceDetails.ResourceType and any key the schema does not declare as a property must refuse the request with InvalidParameterValueException and the message above (resource type taken from the request), with no evaluation created or listed.
Traces: config__ec2.proactive-evaluation-of-raw-describe-subnets-output-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this branch (emulator serving, bootstrap_signal false; 217/249 checks passed, 28 mismatched, 4 errored). The check below is in the failing list and is marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] config__ec2.proactive-evaluation-of-raw-describe-subnets-output-rejected:
  File "check_config__ec2_proactive_evaluation_of_raw_describe_subnets_output_rejected.py", line 112, in run
    got = _refused(lambda: start(raw, refused_context))
  File "...", line 43, in _refused
    raise AssertionError(f"the evaluation was started: {answer!r}")
  AssertionError: the evaluation was started: '4097b155-87dc-4001-9a09-efce2f69b633-f57cf05d46e'

Request (check source, lines 6471-6505 of the replay report):
  config.start_resource_evaluation(
      EvaluationMode='PROACTIVE',
      EvaluationContext={'EvaluationContextIdentifier': '<name>-raw'},
      ResourceDetails={'ResourceId': '<subnet-id>', 'ResourceType': 'AWS::EC2::Subnet',
                       'ResourceConfiguration': json.dumps({VpcId, CidrBlock, AvailabilityZone,
                           MapPublicIpOnLaunch, State, AvailableIpAddressCount, DefaultForAz,
                           SubnetArn, OwnerId}),
                       'ResourceConfigurationSchemaType': 'CFN_RESOURCE_SCHEMA'})
  expected: ClientError ('InvalidParameterValueException', "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type.")
  observed: 200 with ResourceEvaluationId '4097b155-…-f57cf05d46e'

The positive control in the same check passed: the four schema properties alone were accepted and GetResourceEvaluationSummary echoed them, and ListResourceEvaluations listed that one id under its context — so the operation works, only the schema gate is absent. The check then also expects each describe-only field alone beside the properties to be refused, and ListResourceEvaluations for the refused context to be empty. The subnet/VPC ids and the evaluation id are per-run values and are not part of the requirement; the requirement is the 400/InvalidParameterValueException refusal with the quoted message (fixed text, with the resource type taken from the request) and that nothing is recorded for a refused call.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator, replay simparity-behavioral-aws-v1 and re-replay the check id in trace_ids.
2. `ec2 create-vpc --cidr-block 10.62.0.0/16` then `ec2 create-subnet --vpc-id <vpc> --cidr-block 10.62.8.0/24`; `ec2 describe-subnets --subnet-ids <subnet>` to get the entry.
3. Positive control: `config start-resource-evaluation --evaluation-mode PROACTIVE --evaluation-context EvaluationContextIdentifier=ctl --resource-details ResourceId=<subnet>,ResourceType=AWS::EC2::Subnet,ResourceConfigurationSchemaType=CFN_RESOURCE_SCHEMA,ResourceConfiguration='{"VpcId":...,"CidrBlock":...,"AvailabilityZone":...,"MapPublicIpOnLaunch":false}'` — accepted, and `config get-resource-evaluation-summary` echoes the configuration.
4. Repeat the call with the whole DescribeSubnets entry as ResourceConfiguration (adding State, AvailableIpAddressCount, DefaultForAz, SubnetArn, OwnerId), and once per describe-only field added alone to the four properties, using a second EvaluationContextIdentifier.
   Observed: each call returns 200 with a ResourceEvaluationId.
   Expected: each call is refused 400 InvalidParameterValueException, message "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type."
5. `config list-resource-evaluations --filters EvaluationContextIdentifier=<second context>` — AWS lists nothing, since no refused call starts an evaluation.
