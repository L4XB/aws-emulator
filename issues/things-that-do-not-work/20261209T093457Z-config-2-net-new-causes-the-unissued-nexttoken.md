Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.remediation-execution-status-unissued-page-token-rejected config.resource-config-history-unordered-time-window-rejected
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.remediation-execution-status-unissued-page-token-rejected|run#4|AssertionError|assert got == ("InvalidNextTokenException", ""), (
Issue-Key: config.resource-config-history-unordered-time-window-rejected|run#7|AssertionError|assert reversed_window == ("InvalidTimeRangeException", ""), (
Issue-Commit: 7b478f4d2891f127360fddff18179a35c4b626d8

# config: 2 net-new causes — the unissued-NextToken refusal of DescribeRemediationExecutionStatus and the reversed-window refusal of GetResourceConfigHistory both carry an emulator-authored Message where AWS serves none

> _Note: this issue was identified against the code base at commit `7b478f4d2891f127360fddff18179a35c4b626d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRemediationExecutionStatus

## Description
Two independent negative-path refusals in the AWS Config emulator return the correct error code and status but attach a Message the real service does not send. Both are message-fidelity defects in the pre-lookup validation of two different operations, so they are two causes.

Cause 1 of 2: DescribeRemediationExecutionStatus refuses an unissued NextToken with an invented Message.
AWS: Smithy (com.amazonaws.configservice) models DescribeRemediationExecutionStatus's error InvalidNextTokenException as a client error, httpError 400, with a single OPTIONAL member `message` (target ErrorMessage); the shape doc is "The specified next token is not valid. Specify the nextToken string that was returned in the previous response to get the next page of results." The model therefore does not require any message text. Recorded behavior: for a NextToken value Config never issued, AWS answers 400 InvalidNextTokenException with NO message at all — the error's `message` member is absent, so botocore surfaces Error.Message as the empty string. The refusal is also decided ahead of the config-rule lookup (the rule name in the request was never created). Status and code recorded: 400 / InvalidNextTokenException; message: none.
Emulator: answers code InvalidNextTokenException but with Message "The nextToken provided is invalid" — text the emulator authors itself. Replay output: `an unissued page token was answered with ('InvalidNextTokenException', 'The nextToken provided is invalid')`. Nothing in that string is a per-run value; it is wholly fixed text that AWS does not emit, so the divergence is the presence of the member, not its interpolated parts.
Why: a client that distinguishes Config's message-less pagination refusal from the message-bearing refusals of its neighbours — error-mapping layers, SDK retry/paging wrappers, and recorded-contract assertions that compare (Code, Message) pairs — reads a message where AWS guarantees none and classifies the failure differently, or fails an equality assertion that holds against AWS.
Fix: the NextToken validation of the DescribeRemediationExecutionStatus handler and the error construction it uses, in the configservice crate's ops module (services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/). InvalidNextTokenException must be serialized with its `message` member omitted.
Traces: config.remediation-execution-status-unissued-page-token-rejected.

Cause 2 of 2: GetResourceConfigHistory refuses a reversed time window with an invented Message.
AWS: Smithy models GetResourceConfigHistory's error InvalidTimeRangeException as a client error, httpError 400, with a single OPTIONAL member `message` (target ErrorMessage); the shape doc is "The specified time range is not valid. The earlier time is not chronologically before the later time." Recorded behavior: when earlierTime is after laterTime, AWS answers 400 InvalidTimeRangeException with NO message member, and does so ahead of the resource lookup (the resourceId in the request was never discovered). Status and code recorded: 400 / InvalidTimeRangeException; message: none. The documented rule — earlierTime must be chronologically before laterTime — is the requirement; the absence of message text is what the recording shows.
Emulator: answers code InvalidTimeRangeException but with Message "the specified time range is not valid: earlierTime is not chronologically before laterTime". Replay output: `a window whose earlier bound follows its later bound answered ('InvalidTimeRangeException', 'the specified time range is not valid: earlierTime is not chronologically before laterTime')`. Again the whole string is fixed emulator-authored text (a lower-cased paraphrase of the Smithy shape doc), with no request- or state-derived parts, and AWS sends no message at all.
Why: the same client-side error-mapping and contract-assertion breakage as cause 1, on the resource-history read path; callers that branch on message content for time-window errors see text AWS never produces.
Fix: the earlierTime/laterTime ordering validation of the GetResourceConfigHistory handler and its error construction, in the same ops module. InvalidTimeRangeException must be serialized with its `message` member omitted.
Traces: config.resource-config-history-unordered-time-window-rejected.

Neither check reached its control assertion (the ordered-window ResourceNotDiscoveredException refusal, and the token-less NoSuchRemediationConfigurationException refusal), so this issue makes no claim about those; they will be exercised once the two message serializations are corrected.

Related but not covering: open issues 20261022T190340Z-config-putconfigrule-and-putdeliverychannel-are-overly-permissive-inconsistent.md and 20261207T164252Z-config-2-net-new-causes-a-custom-conformance.md concern PutConfigRule/PutDeliveryChannel permissiveness and conformance-pack/StartRemediationExecution behavior, not these two refusal messages.

## Evidence
Check config.remediation-execution-status-unissued-page-token-rejected (mismatch):
  request: DescribeRemediationExecutionStatus(ConfigRuleName=<unique never-created rule>, NextToken="unissued-page-marker-0001")
  expected (AWS, recorded): ('InvalidNextTokenException', '')  — 400, code InvalidNextTokenException, no message member
  actual (emulator): ('InvalidNextTokenException', 'The nextToken provided is invalid')
  assertion: AssertionError: an unissued page token was answered with ('InvalidNextTokenException', 'The nextToken provided is invalid')

Check config.resource-config-history-unordered-time-window-rejected (mismatch):
  request: GetResourceConfigHistory(resourceType="AWS::S3::Bucket", resourceId=<unique never-discovered name>, earlierTime=<now-1d>, laterTime=<now-3d>)  i.e. earlierTime after laterTime
  expected (AWS, recorded): ('InvalidTimeRangeException', '')  — 400, code InvalidTimeRangeException, no message member
  actual (emulator): ('InvalidTimeRangeException', 'the specified time range is not valid: earlierTime is not chronologically before laterTime')
  assertion: AssertionError: a window whose earlier bound follows its later bound answered ('InvalidTimeRangeException', 'the specified time range is not valid: earlierTime is not chronologically before laterTime')

Smithy (com.amazonaws.configservice): InvalidNextTokenException — errorKind client, httpError 400, members {message: ErrorMessage} (optional); InvalidTimeRangeException — errorKind client, httpError 400, members {message: ErrorMessage} (optional). Both messages are optional, and the recordings show AWS omitting them for these two refusals.

## Steps to Reproduce
1. Point a botocore/boto3 `config` client at the emulator.
2. Cause 1: call describe_remediation_execution_status(ConfigRuleName="sim2real-behav-cfg-rule-<unique>", NextToken="unissued-page-marker-0001") for a rule that was never created. Catch ClientError and read (response['Error']['Code'], response['Error'].get('Message','')). AWS gives ('InvalidNextTokenException', ''); the emulator gives ('InvalidNextTokenException', 'The nextToken provided is invalid').
3. Cause 2: with later = now(UTC, microsecond=0) - 1 day and earlier = later - 2 days, call get_resource_config_history(resourceType="AWS::S3::Bucket", resourceId="sim2real-behav-cfg-bucket-<unique>", earlierTime=later, laterTime=earlier) — the bounds deliberately reversed. AWS gives ('InvalidTimeRangeException', ''); the emulator gives ('InvalidTimeRangeException', 'the specified time range is not valid: earlierTime is not chronologically before laterTime').
4. Equivalently, replay the two behavioral checks named in trace_ids.
