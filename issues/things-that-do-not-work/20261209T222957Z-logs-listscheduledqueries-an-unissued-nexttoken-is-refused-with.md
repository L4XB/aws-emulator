Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.list-scheduled-queries-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.list-scheduled-queries-unissued-next-token-rejected|run#27|AssertionError|assert code == "ValidationException" and message.startswith(head) and message.endswith(tail), (
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# logs ListScheduledQueries: an unissued nextToken is refused with an emulator-authored "The specified nextToken is invalid." instead of AWS's pagination-token decoding message

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListScheduledQueries

## Description
Cause 1 of 1: CloudWatch Logs ListScheduledQueries refuses a nextToken it never issued with the right error code and status but the wrong message text. Failing check id: logs.list-scheduled-queries-unissued-next-token-rejected.

AWS: Smithy (com.amazonaws.cloudwatchlogs, logs-2014-03-28): ListScheduledQueries input member nextToken targets NextToken with @length min 1; the operation is @paginated (inputToken/outputToken nextToken, items scheduledQueries, pageSize maxResults); its modeled errors are AccessDeniedException, InternalServerException, ThrottlingException and ValidationException (client error, httpError 400). Recorded behavior for the refusal text: a syntactically present but undecodable token the service never minted is refused with HTTP 400, error code ValidationException and the message "Pagination token exception in operation '<operation>': decoding error; possible tampering detected". The fixed text of that message is the prefix "Pagination token exception in operation '" and the suffix "': decoding error; possible tampering detected"; the only variable part is the service's own (masked) internal operation name quoted between them — it is not the public operation name and must not be invented from the request. The surrounding legs of the same recording succeed: a maxResults=1 first page over two scheduled queries carries a nextToken, and following that issued token pages through the remaining queries without repeating one.

Emulator: the same call is refused with error code ValidationException but the message "The specified nextToken is invalid." — a message of the emulator's own wording, with none of AWS's fixed text. The replay records the refusal it got as ('ValidationException', 'The specified nextToken is invalid.').

Why: a client cannot distinguish a tampered/stale pagination cursor from any other request-validation failure. Callers (and SDK/CLI wrappers, retry middleware and operator runbooks) that key off AWS's pagination-token wording to drop a cached cursor and restart the listing instead see an opaque generic validation message, so a broken cursor is reported as a bad request parameter and paging code that would otherwise recover does not.

Why this is net-new: open issue 20261209T153623Z-logs-refusals-carry-the-wrong-error-code-wording.md collects other logs refusal-wording divergences but carries neither this operation nor this replay key, so it does not cover this one.

Fix: the ListScheduledQueries handler's nextToken validation path — specifically the error raised by the pagination-token decoder shared by the logs listings, which must produce AWS's pagination-token-exception message (fixed prefix/suffix with the service's masked operation name between them) rather than a hand-written "The specified nextToken is invalid." sentence. HTTP status 400 and code ValidationException are already correct.

Traces: logs.list-scheduled-queries-unissued-next-token-rejected.

## Evidence
Expected (AWS): ListScheduledQueries(maxResults=1, nextToken="$$not-an-issued-token$$") -> HTTP 400, Error.Code "ValidationException", Error.Message starting with "Pagination token exception in operation '" and ending with "': decoding error; possible tampering detected".

Actual (emulator): HTTP 400, Error.Code "ValidationException", Error.Message "The specified nextToken is invalid." The check's assertion reports: AssertionError: an unissued nextToken was refused with ('ValidationException', 'The specified nextToken is invalid.').

## Steps to Reproduce
1. logs.CreateLogGroup for a fresh group; read its ARN via logs.DescribeLogGroups (strip the ':*' suffix).
2. iam.CreateRole trusting logs.amazonaws.com and iam.PutRolePolicy granting logs:StartQuery/logs:GetQueryResults on '<group arn>:*'.
3. logs.CreateScheduledQuery twice (queryLanguage=CWLI, queryString='stats count(*) by bin(5m)', scheduleExpression='cron(30 4 ? * MON *)', startTimeOffset=600, state=DISABLED, executionRoleArn=<role arn>, logGroupIdentifiers=[<group arn>]).
4. logs.ListScheduledQueries(maxResults=1) and confirm a nextToken is returned.
5. logs.ListScheduledQueries(maxResults=1, nextToken='$$not-an-issued-token$$'). AWS refuses with ValidationException and the pagination-token decoding message; the emulator refuses with ValidationException and 'The specified nextToken is invalid.'
