Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected
Issue-Key: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected|_create_crawler_until_stable#24|Timeout|time.sleep(interval_s)
Issue-Commit: dba3df56ff8e11733abf24111e2349f44d8bc6cf

# dynamodb__glue__iam: the Glue DynamoDB-target crawler permission differential reaches no verdict — CreateCrawler with a role lacking dynamodb:DescribeTable never settles on its InvalidInputException refusal and the check is killed at the 60 s cap

> _Worked and needs no further fixer: cause 1 of 1 was DECLINED as "no divergence on any graded
> value", and this report lives under things-that-now-work/ for that reason. Every value the check
> grades is already produced as recorded — the refusal's 400 and `InvalidInputException` with the
> relayed DynamoDB `AccessDeniedException` sentence (its request id in that service's own
> uppercase-alphanumeric form), the refused create leaving no crawler and no catalog table
> (`GetTable` answering exactly "Entity Not Found"), the identical create admitted once the grant
> is in force, `StartCrawler` driving the crawler back to `READY` with `LastCrawl.Status`
> `SUCCEEDED`, and the catalog table carrying `Parameters.classification` `dynamodb`. What never
> settles is the CHECK's own wrapper, quoted under ## Evidence: it retries while
> `Error.Code == "InvalidInputException"` and the message contains "is not authorized to perform"
> — the wording AWS itself uses for this refusal — for a 120 s window, which is twice the
> harness's 60 s per-check cap, so no faithful answer can end that loop early. The evidence is
> `core/router/tests/all/glue_dynamodb_crawler_grant_differential.rs`, which asserts every one of
> those values over a table of grant forms and placements rather than the recorded input alone._

> _Note: this issue was identified against the code base at commit `dba3df56ff8e11733abf24111e2349f44d8bc6cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCrawler

## Description
Cause 1 of 1: Glue CreateCrawler with a DynamoDBTargets path, driven by a role that cannot DescribeTable the target table, never settles on the authorization refusal AWS gives, so the whole deny-then-grant differential reaches no verdict (the check is killed at the harness's 60 s per-check cap).
Failing check ids for this cause: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected.
AWS: Smithy (com.amazonaws.glue#AWSGlue): CreateCrawler takes required Name, Role and Targets and models AlreadyExistsException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException (all client errors, HTTP 400). Recorded behavior for this path: CreateCrawler with Targets={'DynamoDBTargets': [{'Path': <table>}]} and a role that trusts glue.amazonaws.com but has no dynamodb:DescribeTable is refused 400 InvalidInputException whose message relays the downstream DynamoDB denial verbatim — fixed text "User: ", "is not authorized to perform: dynamodb:DescribeTable on resource: ", "because no identity-based policy allows the dynamodb:DescribeTable action (Service: AmazonDynamoDBv2; Status Code: 400; Error Code: AccessDeniedException; Request ID: ", "; Proxy: null)" — with the assumed-role principal ARN (arn:aws:sts::<account>:assumed-role/<role-name>/AWS-Crawler), the target table's ARN and a per-call Request ID as the variable parts. The refused call leaves NO crawler (GetCrawler -> EntityNotFoundException) and NO catalog table (GetTable -> EntityNotFoundException with message "Entity Not Found"); after dynamodb:DescribeTable and dynamodb:Scan are granted to the same role, the identical CreateCrawler succeeds, StartCrawler returns the crawler to State=READY with LastCrawl.Status=SUCCEEDED, and the catalog table carries Parameters.classification = "dynamodb".
Emulator: the scenario produces no verdict at all — "Check timed out after 60.0s". The sequence (DynamoDB CreateTable/PutItem, IAM CreateRole + AttachRolePolicy of arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole, Glue CreateDatabase, then CreateCrawler retried while it answers a retryable InvalidInputException containing "unable to assume provided role" or "is not authorized to perform") never reaches the point where CreateCrawler's answer is stable, so neither the refusal's code and message nor the no-crawler/no-catalog-table aftermath nor the post-grant successful crawl is ever observed.
Why: a client cannot distinguish an unauthorized Glue crawler role from an authorized one against the emulator. Every behaviour the differential pins is unreachable: the InvalidInputException wrapping of DynamoDB's AccessDeniedException, the all-or-nothing property that a refused CreateCrawler creates nothing, and the recovery path where granting dynamodb:DescribeTable/Scan makes the identical call succeed and the crawl classify the table as "dynamodb".
Fix: the Glue CreateCrawler handler's DynamoDB-target authorization check (it must evaluate the supplied role's identity-based policy against dynamodb:DescribeTable on the target table's ARN and relay the denial as InvalidInputException, creating no crawler), the Glue crawler-run execution path that populates the catalog table and its classification parameter, and whichever of those calls fails to settle within a client's wait.
Traces: the failing check id listed above, as an example.

## Evidence
Expected: CreateCrawler(Name, Role=<role with no dynamodb:DescribeTable>, DatabaseName, Targets={'DynamoDBTargets':[{'Path': <table>}]}) -> 400 InvalidInputException with message "User: arn:aws:sts::<account>:assumed-role/<role-name>/AWS-Crawler is not authorized to perform: dynamodb:DescribeTable on resource: <table-arn> because no identity-based policy allows the dynamodb:DescribeTable action (Service: AmazonDynamoDBv2; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)"; then GetCrawler -> EntityNotFoundException, GetTable -> EntityNotFoundException "Entity Not Found"; then, after PutRolePolicy granting dynamodb:DescribeTable and dynamodb:Scan on the table ARN, the identical CreateCrawler succeeds, StartCrawler leads back to State READY with LastCrawl.Status SUCCEEDED, and GetTable's Parameters['classification'] == 'dynamodb'. The account id, role name, table ARN and Request ID are per-run values; the fixed text and the structure are the requirement.

Actual: "Check timed out after 60.0s" — the check is killed at the per-check cap with no CreateCrawler verdict, no refusal code or message, and no crawl result ever produced.

## Steps to Reproduce
1. DynamoDB CreateTable (itemId HASH, PAY_PER_REQUEST), wait table_exists, PutItem one item.
2. IAM CreateRole with a trust policy allowing glue.amazonaws.com sts:AssumeRole, then AttachRolePolicy arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole (no dynamodb permissions).
3. Glue CreateDatabase, then CreateCrawler(Name, Role=<that role ARN>, DatabaseName, Targets={'DynamoDBTargets':[{'Path': <table name>}]}). AWS refuses it 400 InvalidInputException relaying DynamoDB's AccessDeniedException for dynamodb:DescribeTable and creates neither a crawler nor a catalog table; the emulator never settles on an answer and the scenario is killed at the 60 s cap.
4. PutRolePolicy granting dynamodb:DescribeTable and dynamodb:Scan on the table ARN, re-issue the identical CreateCrawler (must now succeed), StartCrawler, poll GetCrawler for State READY and LastCrawl.Status SUCCEEDED, then GetTable and check Parameters['classification'] == 'dynamodb'.
5. Or replay the check id in trace_ids.
