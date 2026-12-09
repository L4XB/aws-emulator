Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-accept-inbound-connection-id-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-accept-inbound-connection-id-length-bounds opensearch-legacy-engine-domain-newer-api-refusals opensearch-create-domain-jwt-roles-key-length-bounds opensearch-create-vpc-endpoint-domain-arn-length-bounds opensearch-replication-calls-on-standalone-domain-refused opensearch-semantic-index-lifecycle opensearch-application-collection-migration-run opensearch-direct-query-cloudwatch-source-add-read-list-delete
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|AcceptInboundConnection|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: opensearch|AcceptInboundConnection|4xx->4xx|status
Issue-Key: opensearch|GetDataSource|4xx->4xx|$.message
Issue-Key: opensearch|GetDataSource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: opensearch|GetDataSource|4xx->4xx|status
Issue-Key: opensearch|CreateDomain|4xx->4xx|$.message
Issue-Key: opensearch|CreateVpcEndpoint|4xx->4xx|$.message
Issue-Key: opensearch|StartDomainMaintenance|4xx->4xx|$.message
Issue-Key: opensearch|AddReplicationPeer|4xx->4xx|$.message
Issue-Key: opensearch|CreateIndex|4xx->4xx|$.message
Issue-Key: opensearch|GetMigration|4xx->4xx|$.message
Issue-Key: opensearch|AddDirectQueryDataSource|4xx->4xx|$.message
Issue-Related: 20261209T121148Z-opensearch-constraint-refusal-message-text-diverges-from-aws.md
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: refusals answer the wrong status, error class and message on nine request paths

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptInboundConnection

## Description
Nine opensearch refusal paths diverge from AWS: two return the wrong HTTP status and error class entirely, and seven answer emulator-authored prose where AWS has its own fixed sentence. 9 causes.

Cause 1 of 9 — AcceptInboundConnection validates after the state lookup.
AWS: Smithy: AcceptInboundConnection declares ValidationException (400) and ResourceNotFoundException. For a filter value past its length bound AWS refuses the REQUEST first: 400 ValidationException "1 validation error detected: Value '[<value>]' at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\-\_\.]+]" (fixed frame; the value and member path come from the request).
Emulator: looks the connection up first and answers 404 ResourceNotFoundException "Connection ID <id> does not exist".
Why: the caller is told the connection is missing when the real problem is that its id is too long to be one. It retries lookups for an id that can never resolve instead of correcting the input.
Fix: the AcceptInboundConnection handler's ordering — validate before any state lookup.
Traces: opensearch-accept-inbound-connection-id-length-bounds#task#4 (and #task#5).

Cause 2 of 9 — GetDataSource on a legacy engine returns ValidationException instead of DisabledOperationException.
AWS: Smithy: GetDataSource declares DisabledOperationException with httpError 409. On a domain whose engine version does not support the operation, AWS answers 409 DisabledOperationException "This operation is not supported for this domain version." (fixed text, no variable part) — the version check precedes the data-source lookup.
Emulator: answers 400 ValidationException "DataSource with name <name> doesn't exist."
Why: DisabledOperationException tells the client the operation is unavailable for this domain and will stay unavailable until the domain is upgraded; a 400 about a missing data source sends it to create one, which will also be refused.
Fix: the GetDataSource handler — gate on engine-version support before resolving the data source, and raise DisabledOperationException.
Traces: opensearch-legacy-engine-domain-newer-api-refusals#task#6.

Cause 3 of 9 — CreateDomain reports the wrong precondition for advanced security options.
AWS: for advanced security options requested without node-to-node encryption, AWS answers 400 with "You must enable node-to-node encryption to use advanced security options." (fixed text, no variable part) — the encryption precondition is checked first.
Emulator: answers 400 with "You must specify a master user ARN in MasterUserOptions when the internal user database is not enabled."
Why: the caller is told to add a master user ARN. It does so, the request is refused again, and it never learns that node-to-node encryption is the missing prerequisite.
Fix: the CreateDomain advanced-security precondition ordering and messages.
Traces: opensearch-create-domain-jwt-roles-key-length-bounds#task#1 (and #task#2).

Cause 4 of 9 — CreateVpcEndpoint reports a domain/permission problem for a missing subnet.
AWS: answers 400 with "The request does not contain a valid subnet Id." (fixed text, no variable part).
Emulator: answers 400 with "Either the domain doesn't exist, it doesn't support creation of VPC endpoints, or you don't have permission to create a VPC endpoint for the domain."
Why: the message names three causes, none of which is the actual one. The caller investigates domain existence and IAM permissions instead of fixing the subnet in its VpcOptions.
Fix: the CreateVpcEndpoint validation ordering — validate VpcOptions.SubnetIds before the domain-eligibility check.
Traces: opensearch-create-vpc-endpoint-domain-arn-length-bounds#task#1 (and #task#2).

Cause 5 of 9 — StartDomainMaintenance's missing-parameter refusal is re-worded.
AWS: answers 400 with "Invalid parameters provided in request" (fixed text, no variable part).
Emulator: answers 400 with "NodeId is required to start domain maintenance".
Why: message text is part of the error contract; a client matching AWS's sentence to classify the refusal falls through to its generic branch. (The emulator's sentence also asserts NodeId is required, which contradicts the model: Smithy marks StartDomainMaintenance.NodeId optional, @length 10..40.)
Fix: the StartDomainMaintenance input-validation message.
Traces: opensearch-legacy-engine-domain-newer-api-refusals#task#8.

Cause 6 of 9 — AddReplicationPeer's self-replication refusal is re-worded and leaks the ARN.
AWS: answers 400 with "A domain cannot replicate to itself." (fixed text, no variable part).
Emulator: answers 400 with "Domain cannot replicate with itself: <domainArn>" — different wording plus a value AWS does not include.
Why: as cause 5; and a client that logs or compares the message gets a per-domain string where AWS has a constant one.
Fix: the AddReplicationPeer self-reference check's message.
Traces: opensearch-replication-calls-on-standalone-domain-refused#task#5.

Cause 7 of 9 — CreateIndex's already-exists refusal is re-worded.
AWS: answers 409 with "Index <indexName> already exists" — "Index " and " already exists" are fixed, the index name comes from the request.
Emulator: answers 409 with "Index <indexName> already exists in domain <domainName>." — extra clause and a trailing period.
Why: as cause 5, on a conflict a client is expected to handle by name; the altered sentence breaks message-based classification.
Fix: the CreateIndex conflict error construction.
Traces: opensearch-semantic-index-lifecycle#task#5.

Cause 8 of 9 — GetMigration's not-found message inverts the sentence.
AWS: answers 404 with "Migration <migrationId> not found" — "Migration " and " not found" are fixed, the id comes from the request.
Emulator: answers 404 with "Migration not found: <migrationId>".
Why: as cause 5.
Fix: the GetMigration not-found error construction.
Traces: opensearch-application-collection-migration-run#task#11.

Cause 9 of 9 — AddDirectQueryDataSource's duplicate refusal is re-worded.
AWS: answers 400 with "Datasource already exists." (fixed text, no variable part).
Emulator: answers 400 with "DirectQueryDataSource with name <name> already exists."
Why: as cause 5.
Fix: the AddDirectQueryDataSource duplicate-name error construction.
Traces: opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#8.

## Evidence
Cause 1: expected status 400 with $.message "1 validation error detected: Value '[<101-char value>]' at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\-\_\.]+]"; actual status 404, x-amzn-errortype 'ResourceNotFoundException', $.message 'Connection ID <id> does not exist'.
Cause 2: expected status 409, x-amzn-errortype 'DisabledOperationException', $.message 'This operation is not supported for this domain version.'; actual status 400, x-amzn-errortype 'ValidationException', $.message "DataSource with name never_added_source doesn't exist."
Cause 3: expected $.message 'You must enable node-to-node encryption to use advanced security options.'; actual 'You must specify a master user ARN in MasterUserOptions when the internal user database is not enabled.' (400 both sides).
Cause 4: expected $.message 'The request does not contain a valid subnet Id.'; actual "Either the domain doesn't exist, it doesn't support creation of VPC endpoints, or you don't have permission to create a VPC endpoint for the domain."
Cause 5: expected $.message 'Invalid parameters provided in request'; actual 'NodeId is required to start domain maintenance'.
Cause 6: expected $.message 'A domain cannot replicate to itself.'; actual 'Domain cannot replicate with itself: arn:aws:es:<region>:<account>:domain/<domainName>'.
Cause 7: expected $.message 'Index <indexName> already exists'; actual 'Index <indexName> already exists in domain <domainName>.' (409 both sides).
Cause 8: expected $.message 'Migration <migrationId> not found'; actual 'Migration not found: <migrationId>' (404 both sides).
Cause 9: expected $.message 'Datasource already exists.'; actual 'DirectQueryDataSource with name <name> already exists.' (400 both sides).

## Steps to Reproduce
1. opensearch-accept-inbound-connection-id-length-bounds#task#4 — DescribeInboundConnections/AcceptInboundConnection with a 101-character filter value; expect the 400 validation refusal, not 404.
2. opensearch-legacy-engine-domain-newer-api-refusals#task#6 — GetDataSource on a legacy-engine domain; expect 409 DisabledOperationException.
3. opensearch-create-domain-jwt-roles-key-length-bounds#task#1 — CreateDomain with AdvancedSecurityOptions and node-to-node encryption off.
4. opensearch-create-vpc-endpoint-domain-arn-length-bounds#task#1 — CreateVpcEndpoint with no valid subnet id.
5. opensearch-legacy-engine-domain-newer-api-refusals#task#8 — StartDomainMaintenance with an action requiring NodeId and no NodeId.
6. opensearch-replication-calls-on-standalone-domain-refused#task#5 — AddReplicationPeer naming the domain itself.
7. opensearch-semantic-index-lifecycle#task#5 — CreateIndex for an existing index.
8. opensearch-application-collection-migration-run#task#11 — GetMigration for an unknown migration id.
9. opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#8 — AddDirectQueryDataSource with an existing name.
