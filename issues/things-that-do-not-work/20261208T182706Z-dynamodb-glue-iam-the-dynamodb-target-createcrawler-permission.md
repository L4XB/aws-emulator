Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected
Issue-Key: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected|_create_crawler_until_stable#24|Timeout|time.sleep(interval_s)
Issue-Commit: 9f403a1b3ffce73a5b84a967f030440f2ed62080

# dynamodb__glue__iam: the DynamoDB-target CreateCrawler permission-rejection flow reaches no verdict — the check is cut off at the 60 s harness cap with no graded response

> _Note: this issue was identified against the code base at commit `9f403a1b3ffce73a5b84a967f030440f2ed62080`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCrawler

## Description
Cause 1 of 1: the documented Glue-crawler-over-DynamoDB authorization flow (CreateCrawler is refused while the crawler role cannot read the target table, and the identical call is accepted and crawls successfully once dynamodb:DescribeTable/dynamodb:Scan are granted) never produces an observable outcome in the emulator. The only diagnostic is `Error: Check timed out after 60.0s`: no refusal, no acceptance and no crawl state was ever graded.

AWS: Smithy (glue) models CreateCrawler with Name/Role/Targets @required, Targets -> CrawlerTargets.DynamoDBTargets -> DynamoDBTarget{Path = "The name of the DynamoDB table to crawl"}, and the modeled client errors AlreadyExistsException, InvalidInputException ("The input provided was not valid", HTTP 400), OperationTimeoutException, ResourceNumberLimitExceededException. Recorded behavior: CreateCrawler on a DynamoDBTargets path whose role holds only AWSGlueServiceRole is refused with Error.Code `InvalidInputException` and a message that wraps DynamoDB's own refusal verbatim — fixed text `User: <assumed-role ARN> is not authorized to perform: dynamodb:DescribeTable on resource: <table ARN> because no identity-based policy allows the dynamodb:DescribeTable action (Service: AmazonDynamoDBv2; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)`, whose variable parts are taken from the request and from state: the assumed-role ARN is `arn:aws:sts::<account>:assumed-role/<the Role passed to CreateCrawler>/AWS-Crawler`, the resource is the target table's ARN, and the Request ID is the per-call id (a per-run value, not part of the requirement). The refusal is durable, not transient: it is returned for as long as the grant is missing. The refused call creates nothing — GetCrawler answers `EntityNotFoundException` and GetTable answers `EntityNotFoundException` with message `Entity Not Found`. After dynamodb:DescribeTable + dynamodb:Scan are allowed on that table ARN, the identical CreateCrawler succeeds, StartCrawler returns the crawler to State `READY` with LastCrawl.Status `SUCCEEDED`, and the catalog table carries Parameters.classification `dynamodb`.

Emulator: verdict `mismatch`, whole detail `Error: Check timed out after 60.0s`. Nothing was observed: no status, no error code and no crawler/catalog state. Hypothesis (the timeout carries no location): the stall is in one of the flow's bounded waits. The CreateCrawler leg is only re-tried while the call keeps failing with InvalidInputException whose message contains `unable to assume provided role` or `is not authorized to perform`, so the emulator is most likely refusing CreateCrawler durably with a message of that family but one the emulator never resolves — most plausibly `unable to assume provided role`, i.e. the glue.amazonaws.com trust on the freshly created role is never accepted, so the grant-then-succeed half of the flow is never reached. The alternative stall is the preceding DynamoDB `table_exists` wait (a CreateTable whose table never reports ACTIVE) or a StartCrawler that never returns the crawler to READY.

Why: a client cannot tell a real authorization failure from a stuck control plane. Either the crawler is refused forever on a correctly trusted role (so no DynamoDB crawler can ever be created, and the documented "grant the two DynamoDB actions and retry" remediation never works), or the refusal message is not DynamoDB's wrapped AccessDeniedException, so tooling that parses the embedded Service/Status Code/Error Code/Request ID fields to decide which permission to add gets nothing it can act on. Nothing in either case surfaces as an error the client can retry on.

Fix: the Glue CreateCrawler handler — its crawler-role validation (assume-role/trust check against glue.amazonaws.com) and its pre-flight authorization probe of the DynamoDB target, which must surface DynamoDB's AccessDeniedException wrapped in InvalidInputException rather than a non-resolving role-assumption refusal; and the crawler run/state machine that must take the crawler back to READY with LastCrawl.Status SUCCEEDED and classify the catalog table as `dynamodb` once the grant exists.

Traces: dynamodb__glue__iam.dynamodb-crawler-missing-scan-permission-rejected.

## Evidence
Expected: (1) CreateCrawler with Targets={"DynamoDBTargets":[{"Path":"<table>"}]} and a Role holding only arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole is refused with Error.Code `InvalidInputException` and Error.Message `User: arn:aws:sts::<account>:assumed-role/<role>/AWS-Crawler is not authorized to perform: dynamodb:DescribeTable on resource: <table ARN> because no identity-based policy allows the dynamodb:DescribeTable action (Service: AmazonDynamoDBv2; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)`; (2) GetCrawler -> EntityNotFoundException and GetTable -> EntityNotFoundException / `Entity Not Found`; (3) after an inline Allow of dynamodb:DescribeTable+dynamodb:Scan on that table ARN, the identical CreateCrawler is accepted, StartCrawler leads back to State READY with LastCrawl.Status SUCCEEDED, and GetTable returns Parameters.classification `dynamodb`.
Actual: verdict `mismatch`; the entire detail reported by the suite is `Error: Check timed out after 60.0s`. None of the assertions above was reached — no HTTP status, no error code, no message and no crawler or catalog state was ever returned to grade.

## Steps to Reproduce
1. dynamodb:CreateTable with KeySchema itemId (HASH), BillingMode PAY_PER_REQUEST; wait for the table_exists waiter (2 s delay, 30 attempts) and PutItem one item.
2. iam:CreateRole a role trusting glue.amazonaws.com for sts:AssumeRole and attach ONLY arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole.
3. glue:CreateDatabase.
4. glue:CreateCrawler with Role=<that role>, DatabaseName=<that database>, Targets={"DynamoDBTargets":[{"Path":"<table name>"}]}. Expect a durable InvalidInputException whose message wraps DynamoDB's AccessDeniedException for dynamodb:DescribeTable; observe instead that the call never settles on a gradable answer and the run is cut off at the 60 s harness cap.
5. glue:GetCrawler / glue:GetTable(<db>, <table name with '-' replaced by '_'>) — both must answer EntityNotFoundException.
6. iam:PutRolePolicy allowing dynamodb:DescribeTable and dynamodb:Scan on the table ARN, re-issue the identical CreateCrawler (must be accepted), StartCrawler, poll GetCrawler until State=READY and assert LastCrawl.Status=SUCCEEDED and GetTable Parameters.classification=dynamodb.
