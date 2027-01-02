Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codestar-connections.get-connection-after-delete-not-found codestar-connections.delete-connection-removes-from-list codestar-connections.delete-connection-removes-resource-and-rejects-repeat codestar-connections.tag-resource-nonexistent-arn-rejected
Issue-Shape-Id: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Key: codestar-connections.get-connection-after-delete-not-found|run#9|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.delete-connection-removes-from-list|run#13|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.delete-connection-removes-resource-and-rejects-repeat|run#9|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Key: codestar-connections.tag-resource-nonexistent-arn-rejected|run#6|AssertionError|assert err["Message"] == "No connection exists with the ARN", err["Message"]
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# codestar-connections: absent-connection ResourceNotFoundException message is the emulator's own ARN-bearing sentence instead of AWS's fixed "No connection exists with the ARN"

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Cause 1 of 1 — every codestar-connections path that refuses a ConnectionArn resolving to no connection (GetConnection, a repeat DeleteConnection, and TagResource on a connection ARN this account does not hold) returns the right error code and the right HTTP status but an error MESSAGE the emulator authored, so a client that reads the message text sees a sentence AWS never emits. Failing checks: codestar-connections.get-connection-after-delete-not-found, codestar-connections.delete-connection-removes-from-list, codestar-connections.delete-connection-removes-resource-and-rejects-repeat, codestar-connections.tag-resource-nonexistent-arn-rejected.

AWS: Smithy models GetConnection.ConnectionArn as required (@length 0..256, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$) with errors ResourceNotFoundException (httpError 404) and ResourceUnavailableException (httpError 400); DeleteConnection models the same input with ResourceNotFoundException (httpError 404) as its only error; TagResource models ResourceArn (AmazonResourceName, @length 1..1011, same ARN pattern) with ResourceNotFoundException (httpError 404) and LimitExceededException (httpError 429). ResourceNotFoundException carries a single Message member, and the model does not state its text — recorded behavior only: the behavioral recording for all three of these absent-connection refusals is error code ResourceNotFoundException with Message exactly 'No connection exists with the ARN'. That whole sentence is FIXED text; the message has NO variable part — it names neither the ARN, nor the account, nor the member the ARN arrived in. (The sibling repository-link wording in this crate does name its ARN; the connection wording, per the recording, does not.)

Emulator: the shared formatter crate::state::connection_not_found_message builds 'Connection with ARN <connectionArn> was not found' and every absent-connection path uses it — GetConnection and DeleteConnection directly, TagResource through crate::state::absent_resource_message, whose default arm falls through to the same function. Replay saw, for example, Message 'Connection with ARN arn:aws:codestar-connections:<region>:<account>:connection/<uuid> was not found' where the recording requires 'No connection exists with the ARN'. The error code (ResourceNotFoundException) and the status match; only $.Message diverges.

Why: a client, CLI user or test that branches on, logs or asserts the documented not-found text never matches, so a genuinely-absent connection is reported with prose AWS does not produce. Because the emulator's sentence interpolates the ARN, a caller that treats the message as a stable constant (as AWS's fixed sentence permits) also sees it vary per request.

Fix: crate::state::connection_not_found_message in services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/state.rs — the one formatter the GetConnection / DeleteConnection not-found paths and the tag operations' absent_resource_message default arm all call. Emit AWS's fixed sentence with no interpolation; the status and the error code are already correct, so nothing else in those handlers changes.

CONFLICT TO RECONCILE, not a separate defect: the open wire issue 20261230T224249Z-codestar-connections-getconnection-and-deleteconnection-return-generic-not.md asserts the OPPOSITE template for the very same refusal ('Connection with ARN <arn> was not found', from corpus simparity-wire-aws-v1), and the current code and its doc comment were written to that issue. The behavioral corpus replayed here asserts the full message by exact equality against 'No connection exists with the ARN' for GetConnection, repeat DeleteConnection and TagResource alike, so the two corpora disagree and a fixer must satisfy both corpora's checks or establish which recording is the live wording before closing either issue. The other open issue 20261029T175651Z-codestar-connections-error-messages-diverge-from-aws-wording.md covers DeleteHost, GetRepositoryLink and CreateRepositoryLink wording and does NOT cover any of the checks listed here.

## Evidence
Behavioral suite replay (32/48 passed). All four checks are verdict=mismatch; the assertion in each is on err["Message"] after err["Code"] == 'ResourceNotFoundException' already passed.

1) codestar-connections.get-connection-after-delete-not-found — CreateConnection, DeleteConnection, then GetConnection on the deleted ARN:
   check_codestar_connections_get_connection_after_delete_not_found.py line 48: assert err["Message"] == "No connection exists with the ARN"
   AssertionError: Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/72caf421-0bca-42cf-ad12-000000000000 was not found

2) codestar-connections.delete-connection-removes-from-list — same GetConnection-after-delete refusal (line 45):
   AssertionError: Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/4f89daee-07bc-4744-bc3b-000000000000 was not found

3) codestar-connections.delete-connection-removes-resource-and-rejects-repeat (line 32) — fails on the GetConnection-after-delete message, and asserts the identical message for the repeat DeleteConnection:
   AssertionError: Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/a439216a-dc43-4b95-9665-000000000000 was not found

4) codestar-connections.tag-resource-nonexistent-arn-rejected (line 29) — TagResource on a well-formed connection ARN naming nothing:
   AssertionError: Connection with ARN arn:aws:codestar-connections:us-west-2:000000000000:connection/00000000-0000-0000-0000-000000000000 was not found

The ARNs, regions, accounts and uuids above are the values those runs happened to send and are not part of the requirement: the required message is the fixed sentence 'No connection exists with the ARN' with no interpolated value at all.

Code: services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/state.rs lines 973-975 (connection_not_found_message) and lines 1026-1032 (absent_resource_message, default arm); services/.../src/ops/get_connection.rs lines 157-173 (not-found path).

Model references used: smithy_query(operation="GetConnection,DeleteConnection,TagResource") — errors and input constraints as quoted in the description; the model states no message text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. CreateConnection(ConnectionName=<name>, ProviderType='GitHub'), then DeleteConnection(ConnectionArn=<arn>), then GetConnection(ConnectionArn=<arn>). The call is refused with code ResourceNotFoundException (correct); compare Error.Message against the fixed sentence 'No connection exists with the ARN'. The emulator answers 'Connection with ARN <arn> was not found'.
3. Call DeleteConnection(ConnectionArn=<arn>) a second time on that same deleted ARN and compare Error.Message against the same fixed sentence.
4. Call TagResource(ResourceArn='arn:aws:codestar-connections:<region>:<account>:connection/00000000-0000-0000-0000-000000000000', Tags=[{Key,Value}]) for a connection that does not exist and compare Error.Message against the same fixed sentence.
5. In all three the code and status are already right; only Message must change, and it must carry no interpolated ARN.
