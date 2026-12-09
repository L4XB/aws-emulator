Issue-Source: trace-sweep-divergence
Issue-Trace: add-data-source-role-arn-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: add-data-source-role-arn-length-bound application-tag-set-lifecycle describe-inbound-connections-filter-name-length-bounds opensearch-deregister-capability-application-id-charset
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|AddDataSource|4xx->4xx|$.message
Issue-Key: es|AddDataSource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|AddDataSource|4xx->4xx|status
Issue-Key: es|ListTags|4xx->4xx|$.message
Issue-Key: es|ListTags|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|ListTags|4xx->4xx|status
Issue-Key: es|DescribeInboundConnections|4xx->2xx|$.message
Issue-Key: es|DescribeInboundConnections|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: es|DescribeInboundConnections|4xx->2xx|status
Issue-Related: 20261209T121148Z-es-constraint-refusal-message-text-diverges-from-aws.md
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: refusals answer the wrong status and error class on four request paths

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddDataSource

## Description
Four es paths decide the refusal at the wrong point in the handler, so the HTTP status, the x-amzn-errortype and the message all change class — or no refusal is issued at all. 4 causes.

Cause 1 of 4 — AddDataSource runs the domain lookup before input validation.
AWS: Smithy: AddDataSource declares both ValidationException (httpError 400) and ResourceNotFoundException; input members carry their own constraints (DomainName @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, Name @length 3..80, Description @length 0..1000) and the DataSourceType role ARN carries a length bound. AWS validates the request body FIRST and answers 400 ValidationException "<N> validation errors detected: Value '<roleArn>' at '<member path>' failed to satisfy constraint: ..." (fixed frame; the quoted ARN and the member path come from the request, the limits from the model) even when the named domain does not exist.
Emulator: resolves the domain first and answers 404 with ResourceNotFoundException, so the constraint breach is never reported.
Why: a client sending an over-long role ARN is told the domain is missing. It retries against a domain it believes is absent instead of fixing the ARN, and the real defect is invisible.
Fix: the AddDataSource handler's ordering — run request validation before any state lookup.
Traces: add-data-source-role-arn-length-bound#task#1 (cluster also covers #task#2, #task#3, #task#4, #task#7).

Cause 2 of 4 — ListTags classifies an unknown application ARN as a domain ARN validation failure.
AWS: Smithy: ListTags.ARN is @required, httpQuery "arn", @length 20..2048, @pattern ".*"; the operation declares ResourceNotFoundException and ValidationException. For a syntactically valid ARN naming an application that does not exist, AWS answers 404 ResourceNotFoundException with message "Application does not exist" (fixed text, no variable part).
Emulator: answers 400 with x-amzn-errortype ValidationException and the message "Invalid ARN. Domain not found." — it assumes every tagging ARN is a domain ARN.
Why: the caller cannot distinguish "this resource is gone" (retriable after create) from "your ARN is malformed" (never retriable), and application-scoped tagging reads are unusable.
Fix: the ListTags handler's ARN dispatch — resolve the resource type from the ARN's resource segment and raise ResourceNotFoundException for a well-formed ARN whose resource is absent.
Traces: application-tag-set-lifecycle#task#12.

Cause 3 of 4 — DescribeInboundConnections accepts an over-long filter value with 200.
AWS: Smithy: DescribeInboundConnections.Filters -> Filter.Values member carries a length bound; a value past the bound is refused 400 with the message "Invalid input filters provided" (fixed text, no variable part).
Emulator: answers 200 with a connection list and no message or x-amzn-errortype at all.
Why: the filter is silently ignored, so the caller receives connections that do not match the filter it asked for and treats them as matches.
Fix: DescribeInboundConnections input validation — enforce the filter value bounds before the listing executes.
Traces: describe-inbound-connections-filter-name-length-bounds#task#2.

Cause 4 of 4 — DeregisterCapability's not-found message is re-worded.
AWS: 404 with "Application <applicationId> does not exist" — "Application " and " does not exist" are fixed, the id comes from the request.
Emulator: same 404 but "Application <applicationId> not found".
Why: message text is part of the error contract; a client matching AWS's sentence to classify the failure falls through to its generic branch.
Fix: the DeregisterCapability handler's not-found error construction.
Traces: opensearch-deregister-capability-application-id-charset#task#3.

## Evidence
Cause 1: expected status 400 with $.message "2 validation errors detected: Value 'arn:aws:iam::000000000000:role/...' at ... failed to satisfy constraint: ..."; actual status 404 with x-amzn-errortype ResourceNotFoundException.
Cause 2: expected status 404, $.message 'Application does not exist'; actual status 400, $.message 'Invalid ARN. Domain not found.', $headers.x-amzn-errortype 'ValidationException'.
Cause 3: expected status 400, $.message 'Invalid input filters provided' plus an x-amzn-errortype header; actual status 200 with $.message absent and no x-amzn-errortype.
Cause 4: expected $.message 'Application sim2realappa048f55f94a does not exist'; actual 'Application sim2realappa048f55f94a not found' (status 404 both sides).

## Steps to Reproduce
1. add-data-source-role-arn-length-bound#task#1 — call AddDataSource on a non-existent domain with an over-long S3Glue/role ARN; observe 404 instead of the 400 validation refusal.
2. application-tag-set-lifecycle#task#12 — call ListTags?arn=<application ARN of a deleted application>; observe 400 ValidationException instead of 404 'Application does not exist'.
3. describe-inbound-connections-filter-name-length-bounds#task#2 — call DescribeInboundConnections with an over-long filter value; observe 200.
4. opensearch-deregister-capability-application-id-charset#task#3 — call DeregisterCapability for an unknown applicationId; compare the 404 message text.
