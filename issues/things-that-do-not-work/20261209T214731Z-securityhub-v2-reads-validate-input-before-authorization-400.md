Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-finding-statistics-v2-refusal
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-finding-statistics-v2-refusal securityhub-findings-trends-v2-refusal securityhub-findings-v2-refusal
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|$.message
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|status
Issue-Key: securityhub|GetFindingsTrendsV2|4xx->4xx|$.message
Issue-Key: securityhub|GetFindingsTrendsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingsTrendsV2|4xx->4xx|status
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|$.message
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|status
Issue-Commit: 10a0108f33a542c71a7b8058b06b381a8c3e956a

# securityhub v2 reads validate input before authorization: 400 ValidationException instead of 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `10a0108f33a542c71a7b8058b06b381a8c3e956a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFindingStatisticsV2

## Description
This issue bundles 3 causes that share one root fault: on the Security Hub v2 read operations the emulator runs input-shape validation first and never reaches the authorization decision, so a request that AWS refuses with 403 AccessDeniedException comes back as a 400 ValidationException about the input. AWS evaluates the caller's permission for the operation before it validates the request payload, so an unauthorized caller gets the same 403 whatever it put in the body.

Cause 1 of 3: GetFindingStatisticsV2 for a caller without the required permission (request additionally carries MaxStatisticResults=401).
AWS: Smithy (com-amazonaws-securityhub-securityhubapiservice) GetFindingStatisticsV2, POST /findingsv2/statistics, input member MaxStatisticResults @range min 1 max 400; modeled errors AccessDeniedException (client, httpError 403, "You don't have permission to perform the action specified in the request"), ConflictException (409), InternalServerException (500), OrganizationalUnitNotFoundException (400), OrganizationNotFoundException (400), ThrottlingException (429), ValidationException (400). The recording shows status 403 with message "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetAdhocInsightResults". Fixed text: "User: ", " is not authorized to perform: " and the IAM action token for this operation, which is securityhub:GetAdhocInsightResults (this operation authorizes against that action name, not against its own). Variable part: the caller's principal ARN, taken from the signed request's credentials - the account id and user name in the recording are that run's values, not part of the requirement.
Emulator: status 400 with x-amzn-errortype 'ValidationException' and message "1 validation error detected: Value '401' at 'maxStatisticResults' failed to satisfy constraint: Member must have value less than or equal to 400" - the range check fired and the authorization check never ran.
Why: a client cannot distinguish a permission problem from a bad request. Tooling that probes an API to discover which actions its role may call (and the AWS CLI/SDK error handling that surfaces AccessDeniedException to prompt for a policy change) concludes the credentials are fine and the parameters are wrong, so the operator fixes the payload instead of the IAM policy and the call keeps failing. Code that catches AccessDeniedException to fall back to a narrower query never triggers.
Fix: the GetFindingStatisticsV2 handler's ordering - the authorization decision must be evaluated before input validation, and when it denies, the handler must return the modeled AccessDeniedException (403) with the 'User: <principal ARN> is not authorized to perform: securityhub:<action>' message rather than any ValidationException.
Traces: fixture securityhub-finding-statistics-v2-refusal, step task#3.

Cause 2 of 3: GetFindingsTrendsV2 for an unauthorized caller (request carries a malformed timestamp).
AWS: Smithy GetFindingsTrendsV2, POST /findingsTrendsv2, required members StartTime/EndTime (timestamp, date-time); modeled errors AccessDeniedException (403), InternalServerException (500), ThrottlingException (429), ValidationException (400). Recording: status 403, message "User: <principal ARN> is not authorized to perform: securityhub:GetFindingsTrendsV2" - fixed text as in cause 1 with the action token securityhub:GetFindingsTrendsV2; the principal ARN is the caller's.
Emulator: status 400, x-amzn-errortype 'ValidationException', message "invalid timestamp: failed to parse int" - a parse failure surfaced ahead of the authorization check (and in wording that is not an AWS validation message at all).
Why: as cause 1.
Fix: same ordering fix in the GetFindingsTrendsV2 handler.
Traces: fixture securityhub-findings-trends-v2-refusal, steps task#2 and task#3.

Cause 3 of 3: GetFindingsV2 for an unauthorized caller (request carries MaxResults=101).
AWS: Smithy GetFindingsV2, POST /findingsv2, MaxResults @range min 1 max 100; modeled errors AccessDeniedException (403), ConflictException (409), InternalServerException (500), OrganizationalUnitNotFoundException (400), OrganizationNotFoundException (400), ThrottlingException (429), ValidationException (400). Recording: status 403, message "User: <principal ARN> is not authorized to perform: securityhub:GetFindings" - this v2 operation authorizes against the securityhub:GetFindings action.
Emulator: status 400, x-amzn-errortype 'ValidationException', message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Why: as cause 1.
Fix: same ordering fix in the GetFindingsV2 handler.
Traces: fixture securityhub-findings-v2-refusal, step task#3.

Not covered by an open issue: the open securityhub issues concern mutation read-back (20261029T180317Z) and the ListSecurityControlDefinitions catalog (20261119T005715Z); neither touches authorization ordering on the v2 reads.

## Evidence
Cluster service=securityhub|GetFindingStatisticsV2|status=403->400|keys=$.message,$headers.x-amzn-errortype,status - fixture securityhub-finding-statistics-v2-refusal, step task#3, verdict mismatch, expected_status 403, actual_status 400. Detail: "status: expected 403, got 400; $.message: value_mismatch (expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetAdhocInsightResults', got \"1 validation error detected: Value '401' at 'maxStatisticResults' failed to satisfy constraint: Member must have value less than or equal to 400\"); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')".

Cluster service=securityhub|GetFindingsTrendsV2|status=403->400 - fixture securityhub-findings-trends-v2-refusal, step task#2 (also task#3), expected_status 403, actual_status 400. Expected $.message 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetFindingsTrendsV2'; actual 'invalid timestamp: failed to parse int' with x-amzn-errortype 'ValidationException'.

Cluster service=securityhub|GetFindingsV2|status=403->400 - fixture securityhub-findings-v2-refusal, step task#3, expected_status 403, actual_status 400. Expected $.message 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetFindings'; actual "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" with x-amzn-errortype 'ValidationException'.

The account id 000000000000 and user name 'emulator' in the recorded messages are the replay environment's principal, i.e. variable parts of the message template; the fixed text and the securityhub:<action> token are the requirement. Smithy confirms AccessDeniedException (403) is modeled on all three operations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture securityhub-finding-statistics-v2-refusal.
2. At step task#3 the fixture issues POST /findingsv2/statistics (GetFindingStatisticsV2) as a principal that is not authorized for the operation, with MaxStatisticResults=401 in the body.
3. Observe HTTP 400 ValidationException about maxStatisticResults instead of the recorded HTTP 403 with message 'User: <principal ARN> is not authorized to perform: securityhub:GetAdhocInsightResults'.
4. Replay securityhub-findings-trends-v2-refusal step task#2 (POST /findingsTrendsv2 with an unparseable timestamp): the emulator answers 400 'invalid timestamp: failed to parse int' instead of 403 '... not authorized to perform: securityhub:GetFindingsTrendsV2'.
5. Replay securityhub-findings-v2-refusal step task#3 (POST /findingsv2 with MaxResults=101): the emulator answers 400 ValidationException instead of 403 '... not authorized to perform: securityhub:GetFindings'.
6. In each case, send the same request with a VALID payload: the authorization refusal only then appears, confirming validation is evaluated ahead of authorization.
