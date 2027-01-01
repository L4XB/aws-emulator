Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-application-status-check-associations-max-results-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-application-status-check-associations-max-results-range ec2-classic-link-instances-max-results-range ec2-describe-application-status-checks-max-results-range ec2-describe-application-status-max-results-bound ec2-describe-instance-event-windows-max-results-range ec2-describe-instance-topology-max-results-bounds ec2-describe-internet-gateways-max-results-range ec2-describe-secondary-interfaces-max-results-bounds ec2-describe-secondary-networks-max-results-range ec2-get-security-groups-for-vpc-max-results-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeApplicationStatusCheckAssociations|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeApplicationStatusCheckAssociations|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeClassicLinkInstances|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeClassicLinkInstances|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeApplicationStatusChecks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeApplicationStatusChecks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeApplicationStatus|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeApplicationStatus|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInstanceEventWindows|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceEventWindows|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInstanceTopology|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceTopology|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInternetGateways|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInternetGateways|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeSecondaryInterfaces|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeSecondaryNetworks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetSecurityGroupsForVpc|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261217T064940Z-ec2-pagination-refusals-carry-a-canned-invalidmaxresults-body.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 page-size refusals answer InvalidMaxResults instead of each operation's InvalidParameterValue wording

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplicationStatusCheckAssociations

## Description
10 causes. EC2 refuses an out-of-range MaxResults with the error code and message text that the OPERATION defines; the emulator answers one canned pagination refusal (Error.Code 'InvalidMaxResults', message 'Value ( <n> ) for parameter maxResults is invalid. Expecting a value {greater than or equal to|smaller than or equal to} <bound>.') for every operation. The status (400) matches in all ten; the code and/or the message do not. In each message below the fixed text is AWS's; the variable parts are the rejected value and the operation's own documented bounds, taken from the request and the model's @range. Related but NOT covering these clusters (none carries their replay key): 20261217T064940Z-ec2-pagination-refusals-carry-a-canned-invalidmaxresults-body.md and 20261217T064940Z-ec2-maxresults-floor-and-page-size-refusals-answer.md.

Cause 1 of 10: DescribeApplicationStatusCheckAssociations.
  AWS: 400 InvalidParameterValue, "Invalid value '<value>' for parameter MaxResults. MaxResults must be between 5 and 1000." (recorded behavior; MaxResults is a @range-bounded page-size member).
  Emulator: 400 InvalidMaxResults, 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'
  Why: a client branching on Error.Code sees an undocumented code and cannot map the refusal to its parameter.
  Fix: the operation's input validation / error serializer for MaxResults.
  Traces: ec2-application-status-check-associations-max-results-range#task#3

Cause 2 of 10: DescribeClassicLinkInstances.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value greater than 5.'
  Emulator: 400 InvalidMaxResults, '... Expecting a value greater than or equal to 5.'
  Why: both the code and the comparison wording differ from the recorded refusal.
  Fix: DescribeClassicLinkInstances validation.
  Traces: ec2-classic-link-instances-max-results-range#task#1

Cause 3 of 10: DescribeApplicationStatusChecks.
  AWS: 400 InvalidParameterValue, "Invalid value '<value>' for parameter MaxResults. MaxResults must be between 5 and 100."
  Emulator: 400 InvalidMaxResults with the canned message.
  Why: the ceiling AWS names (100) never reaches the client.
  Fix: DescribeApplicationStatusChecks validation.
  Traces: ec2-describe-application-status-checks-max-results-range#task#3

Cause 4 of 10: DescribeApplicationStatus.
  AWS: 400 InvalidParameterValue, 'The value of maxResults exceeds the maximum of 100.'
  Emulator: 400 InvalidMaxResults, 'Value ( 101 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 100.'
  Why: wrong code and wrong message for the ceiling case.
  Fix: DescribeApplicationStatus validation.
  Traces: ec2-describe-application-status-max-results-bound#task#3

Cause 5 of 10: DescribeInstanceEventWindows.
  AWS: 400 InvalidParameterValue, "1 validation error detected: Value '<value>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500".
  Emulator: 400 InvalidMaxResults with the canned 'smaller than or equal to 500' message.
  Why: this operation is one AWS answers in the framework form, and the emulator answers in its own.
  Fix: DescribeInstanceEventWindows validation.
  Traces: ec2-describe-instance-event-windows-max-results-range#task#4

Cause 6 of 10: DescribeInstanceTopology.
  AWS: 400 InvalidParameterValue, 'The maximum number of results per page must be in the range [1:100].'
  Emulator: 400 InvalidMaxResults with the canned message.
  Fix: DescribeInstanceTopology validation.
  Why: the client is told a different rule than AWS states.
  Traces: ec2-describe-instance-topology-max-results-bounds#task#3

Cause 7 of 10: DescribeInternetGateways.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter MaxResults is invalid. Expecting a value greater than or equal to 5.' — note the capitalised member name. Smithy: DescribeInternetGateways.MaxResults targets DescribeInternetGatewaysMaxResults @range min 5 max 1000.
  Emulator: 400 InvalidMaxResults and 'parameter maxResults' in lower camel.
  Why: code wrong; message names the wire member instead of the documented parameter.
  Fix: DescribeInternetGateways validation.
  Traces: ec2-describe-internet-gateways-max-results-range#task#4

Cause 8 of 10: DescribeSecondaryInterfaces.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value less than or equal to 1000.'
  Emulator: 400 InvalidMaxResults, '... smaller than or equal to 1000.'
  Why: 'smaller than' is not AWS's wording.
  Fix: DescribeSecondaryInterfaces validation.
  Traces: ec2-describe-secondary-interfaces-max-results-bounds#task#4

Cause 9 of 10: DescribeSecondaryNetworks. Same two divergences as cause 8 on its own ceiling (1000).
  AWS: 400 InvalidParameterValue, '... Expecting a value less than or equal to 1000.'
  Emulator: 400 InvalidMaxResults, '... smaller than or equal to 1000.'
  Fix: DescribeSecondaryNetworks validation.
  Traces: ec2-describe-secondary-networks-max-results-range#task#4

Cause 10 of 10: GetSecurityGroupsForVpc. Same as cause 8 on its 1000 ceiling.
  AWS: 400 InvalidParameterValue, '... Expecting a value less than or equal to 1000.'
  Emulator: 400 InvalidMaxResults, '... smaller than or equal to 1000.'
  Fix: GetSecurityGroupsForVpc validation.
  Traces: ec2-get-security-groups-for-vpc-max-results-bounds#task#5

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-application-status-check-associations-max-results-range step task#3 — expected 400 Code 'InvalidParameterValue' Message "Invalid value '4' for parameter MaxResults. MaxResults must be between 5 and 1000."; actual 400 Code 'InvalidMaxResults' Message 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'. The other nine clusters show the same canned body against nine different documented messages (see description, one per cause).

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. For each cause, issue the named operation with the out-of-range MaxResults the fixture step sends (e.g. DescribeApplicationStatusCheckAssociations with MaxResults=4) and read $.Response.Errors.Error.Code and .Message.
