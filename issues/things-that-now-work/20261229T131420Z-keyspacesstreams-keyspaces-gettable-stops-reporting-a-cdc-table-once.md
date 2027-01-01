Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: keyspacesstreams.list-streams-refuses-shard-page-token
Issue-Shape-Id: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Key: keyspacesstreams.list-streams-refuses-shard-page-token|_await_stream_arn#6|AssertionError|raise AssertionError(f"table never became ACTIVE with CDC ENABLED; last status {state!r}")
Issue-Finder-Service: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Trace-Services: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# keyspaces GetTable stops reporting a CDC table once a second table is created in the same keyspace: the first table reads back as ResourceNotFoundException forever, so it never reaches ACTIVE

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTable

## Description
Cause 1 of 1: a keyspace holding TWO CDC-enabled tables cannot be read back — GetTable on the FIRST table never reports a status at all, so no caller can ever wait for that table to become usable, and nothing downstream of it (its stream ARN, ListStreams paging across a keyspace's streams) can be exercised. Failing check: keyspacesstreams.list-streams-refuses-shard-page-token. The check is listed by the suite under the heading `keyspacesstreams`; the diverging call is Amazon Keyspaces' GetTable, which the keyspacesstreams checks depend on to obtain a stream ARN.

AWS: CreateTable is asynchronous — "When the request is received, the status of the table is set to CREATING. You can monitor the creation status of the new table by using the GetTable operation, which returns the current status of the table. You can start using a table when the status is ACTIVE" — and "Within a keyspace, table names must be unique", so two DIFFERENTLY named tables coexist in one keyspace and each is independently readable. Smithy (com.amazonaws.keyspaces#KeyspacesService): GetTable input keyspaceName+tableName (both required), output `status` (TableStatus), `cdcSpecification` (CdcSpecificationSummary), `latestStreamArn` (StreamArn, pattern ^arn:(aws[a-zA-Z0-9-]*):cassandra:.+); error ResourceNotFoundException (HTTP 404) means "The operation tried to access a keyspace, table, or type that doesn't exist. The resource might not be specified correctly, or its status might not be ACTIVE." For a table created with cdcSpecification {status: ENABLED, viewType: NEW_IMAGE}, GetTable must eventually answer 200 with status ACTIVE, cdcSpecification.status ENABLED and latestStreamArn containing /keyspace/<keyspace>/table/<table>/stream/ — its fixed text is that ARN layout, its variable parts are the keyspace, table and timestamp of the request/state.

Emulator: after CreateKeyspace(ks) and two accepted CreateTable calls in ks (two distinct names, each with cdcSpecification ENABLED/NEW_IMAGE), polling GetTable(keyspaceName=ks, tableName=<first table>) never yields a status: the check's poll, which tolerates ONLY ResourceNotFoundException and otherwise re-raises, ran out its whole window and reported `table never became ACTIVE with CDC ENABLED; last status None`. A status of None is only reachable when every GetTable in the window answered 404 ResourceNotFoundException, because the handler always serializes `status` for a table it finds. The same poll succeeds in the cloudtrail__keyspacesstreams checks, which create exactly ONE CDC table per keyspace and do reach ACTIVE with CDC ENABLED. Hypothesis: creating the second table in a keyspace evicts or replaces the first table's entry in that keyspace's table map (or the keyspace's settle pass drops it), so the first table stops existing as far as GetTable is concerned even though its CreateTable was accepted with a resourceArn and no DeleteTable was ever issued.

Why: a client cannot use the documented CreateTable/GetTable handshake on any keyspace with more than one table — the standard wait-until-ACTIVE loop never terminates and eventually surfaces a 404 for a table the service itself just created and never deleted. Every multi-table workload (a keyspace with several tables, and any KeyspacesStreams flow that pages ListStreams across a keyspace holding more than one stream) is blocked, and the 404 actively misreports a table that exists as one that does not.

Fix: Amazon Keyspaces' table state and the CreateTable/GetTable handlers — how a keyspace's table collection is keyed and mutated when a second table is inserted, and what the keyspace settle pass retains (services/service-com-amazonaws-keyspaces-keyspacesservice/src/state.rs, src/ops/create_table.rs, src/ops/get_table.rs). GetTable must keep answering 200 with the stored status (CREATING, then ACTIVE), cdcSpecification and latestStreamArn for every table CreateTable accepted and DeleteTable has not removed, regardless of how many sibling tables the keyspace holds.

Traces: keyspacesstreams.list-streams-refuses-shard-page-token — AssertionError at _await_stream_arn: "table never became ACTIVE with CDC ENABLED; last status None", raised for the FIRST of the two CDC tables created in the keyspace.

## Evidence
Expected: GetTable(keyspaceName=<ks>, tableName=<first table>) answers 200 and, once the create settles, reports status 'ACTIVE' with cdcSpecification {'status': 'ENABLED', 'viewType': 'NEW_IMAGE'} and a latestStreamArn containing '/keyspace/<ks>/table/<first table>/stream/' — independently of the second table created in the same keyspace.
Actual: every GetTable for the first table over the full polling window answered 404 ResourceNotFoundException (the only code the check's poll tolerates), so the observed status stayed None and the check failed with `AssertionError: table never became ACTIVE with CDC ENABLED; last status None`. The table was never deleted; its CreateTable had been accepted. The identical poll reaches ACTIVE with CDC ENABLED in the cloudtrail__keyspacesstreams checks, which create only one CDC table per keyspace.

## Steps to Reproduce
1. ks = client('keyspaces'); ks.create_keyspace(keyspaceName='t_two_tables').
2. For each of two distinct names t1, t2: ks.create_table(keyspaceName='t_two_tables', tableName=<name>, schemaDefinition={'allColumns':[{'name':'pk','type':'int'},{'name':'v','type':'text'}],'partitionKeys':[{'name':'pk'}]}, capacitySpecification={'throughputMode':'PAY_PER_REQUEST'}, cdcSpecification={'status':'ENABLED','viewType':'NEW_IMAGE'}) — both are accepted and return a resourceArn.
3. Poll ks.get_table(keyspaceName='t_two_tables', tableName=t1) until status == 'ACTIVE' and cdcSpecification.status == 'ENABLED'.
4. Observe: GetTable for t1 raises ResourceNotFoundException (404) on every attempt, so the poll never sees any status and never terminates; the table was created and not deleted.
5. For contrast, repeat steps 1-3 creating only ONE CDC table in the keyspace: GetTable reports CREATING and then ACTIVE with cdcSpecification ENABLED and a latestStreamArn.
