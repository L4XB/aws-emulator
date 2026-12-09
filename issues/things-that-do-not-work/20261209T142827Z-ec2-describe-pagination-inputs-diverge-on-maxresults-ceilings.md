Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-addresses-attribute-max-results-above-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-addresses-attribute-max-results-above-range ec2-describe-launch-templates-max-results-ceiling ec2-nat-gateways-describe-max-results-above-1000-refused ec2-describe-launch-templates-tag-filtered-pagination ec2-describe-iam-instance-profile-associations-max-results-above-range ec2-describe-addresses-attribute-name-outside-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeAddressesAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeAddressesAttribute|4xx->2xx|$.Response
Issue-Key: ec2|DescribeAddressesAttribute|4xx->2xx|status
Issue-Key: ec2|DescribeLaunchTemplates|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeLaunchTemplates|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeNatGateways|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeNatGateways|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeIamInstanceProfileAssociations|2xx->4xx|$.DescribeIamInstanceProfileAssociationsResponse
Issue-Key: ec2|DescribeIamInstanceProfileAssociations|2xx->4xx|status
Issue-Key: ec2|DescribeAddressesAttribute|2xx->4xx|$.DescribeAddressesAttributeResponse
Issue-Key: ec2|DescribeAddressesAttribute|2xx->4xx|status
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 Describe pagination inputs diverge on MaxResults ceilings tokens and over-refusal

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAddressesAttribute

## Description
The emulator applies one generic MaxResults rule (ceiling 1000, code `InvalidMaxResults`, message `Value ( <n> ) for parameter maxResults is invalid. Expecting a value smaller than or equal to <max>.`) to every paginated Describe, and refuses some requests EC2 answers with 200. EC2's ceiling, code and wording are per operation. 7 causes.

Cause 1 of 7 - DescribeAddressesAttribute MaxResults above the operation's ceiling.
AWS: Smithy: DescribeAddressesAttribute.MaxResults targets AddressMaxResults @range min 1 max 1000, but the recorded service enforces 100: HTTP 400, code `InvalidMaxResults`, message `The specified maximum results (<n>) must be greater than 0 and less than or equal to 100.` (fixed text with the requested value).
Emulator: 400 with the generic message `Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.`
Why: a client that reads the limit out of the message retries with a page size (up to 1000) that EC2 still refuses.
Fix: DescribeAddressesAttribute's pagination validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_addresses_attribute.rs).
Traces: ec2-describe-addresses-attribute-max-results-above-range#task#1.

Cause 2 of 7 - DescribeAddressesAttribute MaxResults=1000 is accepted.
AWS: 400 `InvalidMaxResults`, message `The specified maximum results (1000) must be greater than 0 and less than or equal to 100.` - the value is above the enforced ceiling of 100.
Emulator: HTTP 200 with a normal result page; no refusal at all.
Why: the emulator accepts page sizes EC2 rejects, so a client validated against the emulator fails in production.
Fix: same handler as cause 1 - the enforced ceiling, not only the message.
Traces: ec2-describe-addresses-attribute-max-results-above-range#task#2 (cluster also covers #task#3).

Cause 3 of 7 - DescribeLaunchTemplates MaxResults above 200.
AWS: Smithy: DescribeLaunchTemplates.MaxResults targets DescribeLaunchTemplatesMaxResults @range min 1 max 200. EC2 refuses with 400, code `InvalidParameterValue`, message `Maximum results allowed are between 1 and 200` (fixed text).
Emulator: 400 with code `InvalidMaxResults` and message `Value ( 201 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 200.`
Why: the code is wrong (InvalidParameterValue, not InvalidMaxResults) even though the ceiling is right.
Fix: DescribeLaunchTemplates' pagination validation (.../ops/describe_launch_templates.rs).
Traces: ec2-describe-launch-templates-max-results-ceiling#task#3.

Cause 4 of 7 - DescribeNatGateways MaxResults above 1000.
AWS: Smithy: DescribeNatGateways.MaxResults targets DescribeNatGatewaysMaxResults @range min 5 max 1000. EC2 refuses with 400, code `InvalidParameter`, message `1 validation error detected: Value '<n>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000` - for this operation AWS does return the constraint-style text, under code `InvalidParameter`.
Emulator: 400 `InvalidMaxResults` with `Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.`
Why: the code differs from the one EC2 uses here, so per-operation error handling diverges.
Fix: DescribeNatGateways' pagination validation (.../ops/describe_nat_gateways.rs).
Traces: ec2-nat-gateways-describe-max-results-above-1000-refused#task#2.

Cause 5 of 7 - DescribeLaunchTemplates with an unusable NextToken.
AWS: 400 with the fixed message `Invalid pagination token specified in the request.`
Emulator: 400 with `The passed pagination token is invalid`.
Why: the message is a requirement; log/assertion matching on EC2's wording fails.
Fix: the launch-template pagination-token decoder/serializer (.../ops/describe_launch_templates.rs).
Traces: ec2-describe-launch-templates-tag-filtered-pagination#task#8.

Cause 6 of 7 - DescribeIamInstanceProfileAssociations refuses an in-range MaxResults.
AWS: Smithy: MaxResults targets DescribeIamInstanceProfileAssociationsMaxResults @range min 5 max 1000; the recorded call succeeds with HTTP 200 and an `iamInstanceProfileAssociationSet` (empty in the recording).
Emulator: HTTP 400 - the request is refused and no DescribeIamInstanceProfileAssociationsResponse is produced.
Why: a legal page size is rejected, so pagination over this operation cannot be exercised at all.
Fix: DescribeIamInstanceProfileAssociations' pagination validation (.../ops/describe_iam_instance_profile_associations.rs).
Traces: ec2-describe-iam-instance-profile-associations-max-results-above-range#task#5 (cluster also covers #task#7).

Cause 7 of 7 - DescribeAddressesAttribute refuses a request EC2 answers with 200.
AWS: HTTP 200 with `DescribeAddressesAttributeResponse` carrying a requestId and an empty `addressSet`.
Emulator: HTTP 400 - no response body.
Why: a read that AWS answers successfully fails, breaking any client that lists address attributes.
Fix: DescribeAddressesAttribute's handler (.../ops/describe_addresses_attribute.rs) - the refusal precedence for this input.
Traces: ec2-describe-addresses-attribute-name-outside-enum#task#2.

## Evidence
Replay of simparity-wire-aws-v1:
- expected 'The specified maximum results (1001) must be greater than 0 and less than or equal to 100.'; got 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.' (400/400).
- expected 400 InvalidMaxResults 'The specified maximum results (1000) ... less than or equal to 100.'; got 200 with a result page.
- DescribeLaunchTemplates: expected 'InvalidParameterValue' / 'Maximum results allowed are between 1 and 200'; got 'InvalidMaxResults' / 'Value ( 201 ) ... smaller than or equal to 200.'
- DescribeNatGateways: expected 'InvalidParameter' / "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"; got 'InvalidMaxResults' / generic message.
- DescribeLaunchTemplates token: expected 'Invalid pagination token specified in the request.'; got 'The passed pagination token is invalid'.
- DescribeIamInstanceProfileAssociations: expected 200 + iamInstanceProfileAssociationSet; got 400.
- DescribeAddressesAttribute: expected 200 + addressSet; got 400.

## Steps to Reproduce
1. Replay ec2-describe-addresses-attribute-max-results-above-range steps task#1, task#2 and task#3.
2. Replay ec2-describe-launch-templates-max-results-ceiling#task#3 (MaxResults=201), ec2-nat-gateways-describe-max-results-above-1000-refused#task#2 (MaxResults=1001), ec2-describe-launch-templates-tag-filtered-pagination#task#8 (bad NextToken), ec2-describe-iam-instance-profile-associations-max-results-above-range#task#5 and ec2-describe-addresses-attribute-name-outside-enum#task#2.
