Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__eks.create-scraper-unknown-cluster-arn-rejected
Issue-Key: amp__eks.create-scraper-unknown-cluster-arn-rejected|_refusal#32|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {got!r}")
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# amp__eks: CreateScraper accepts a well-formed EKS cluster ARN for a cluster that does not exist instead of relaying EKS's 404 as a ValidationException

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScraper

## Description
Cause 1 of 1: CreateScraper never resolves source.eksConfiguration.clusterArn against EKS, so a syntactically valid ARN for a cluster that was never created is accepted and a scraper is minted.
AWS: recorded behavior only for the message text; Smithy CreateScraper (POST /scrapers, http code 202) models ValidationException (errorKind client, httpError 400) and ResourceNotFoundException. AMP resolves the cluster named by the source ARN through EKS DescribeCluster, and when EKS has no such cluster the CreateScraper call is refused with HTTP 400, error code ValidationException whose message relays the EKS failure verbatim in the form '<EKS message> (Service: Eks, Status Code: 404, Request ID: <request id>) (SDK Attempt Count: 1)'. Fixed text: the ' (Service: Eks, Status Code: 404, Request ID: ' and ') (SDK Attempt Count: 1)' frame; variable parts: the relayed EKS message, which is EKS's own 'No cluster found for name: <cluster name>.' for the cluster name taken from the request ARN, and the per-call request id. No scraper is created — ListScrapers for the destination workspace stays empty. (The sibling rejection in the same check, a workspace ARN supplied as the source, IS refused correctly today; only the absent-cluster lookup is missing.)
Emulator: the call is accepted with HTTP 202 and answers scraperId, arn, status {statusCode: CREATING} and tags, leaving a scraper attached to the workspace for a cluster that does not exist.
Why: a client that mistypes or references a deleted cluster is told the collector was created; it then waits for a scraper that can never reach a source, and the cross-service consistency AMP guarantees (the ARN must name a cluster EKS actually has) is lost. Cleanup also leaks a scraper that real AWS never created.
Fix: the CreateScraper handler in the amp service crate — after the ARN-shape validation that already runs, resolve the cluster name from source.eksConfiguration.clusterArn against EKS state and, on a not-found, return ValidationException carrying the relayed EKS 404 message instead of creating the scraper.
Traces: amp__eks.create-scraper-unknown-cluster-arn-rejected.

## Evidence
Behavioral check amp__eks.create-scraper-unknown-cluster-arn-rejected (service amp__eks, 0/1 passed).

The check first confirms EKS itself answers ('ResourceNotFoundException', 'No cluster found for name: <cluster>.') for the cluster name, and that a workspace ARN as the source is refused with ValidationException (both pass). It then calls CreateScraper with source.eksConfiguration.clusterArn = arn:<partition>:eks:<region>:<account>:cluster/<cluster> for that absent cluster.

Expected: ValidationException whose message starts with 'No cluster found for name: <cluster>. (Service: Eks, Status Code: 404, Request ID: ' and ends with ') (SDK Attempt Count: 1)'.
Actual: HTTP 202 {'scraperId': 's-…', 'arn': 'arn:aws:aps:<region>:<account>:scraper/s-…', 'status': {'statusCode': 'CREATING'}, 'tags': {…}} — AssertionError: the call was expected to be refused but was accepted.

(Region, account, generated scraper id and request id above are this run's values, not requirements.)

## Steps to Reproduce
Replay amp__eks.create-scraper-unknown-cluster-arn-rejected: create a VPC with two subnets in different AZs and a security group, create an AMP workspace and wait for ACTIVE, then call CreateScraper with scrapeConfiguration.configurationBlob set, destination.ampConfiguration.workspaceArn = the workspace ARN, and source.eksConfiguration.clusterArn = arn:<partition>:eks:<region>:<account>:cluster/<a cluster name that was never created> with those subnetIds and securityGroupIds. Expect a 400 ValidationException relaying EKS's 'No cluster found for name: <cluster>.' and no scraper on the workspace; the emulator returns 202 with a CREATING scraper.
