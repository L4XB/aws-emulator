Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected|run#21|AssertionError|assert refused == ("DBParameterGroupAlreadyExists", f"Parameter group {holder} already exists"), (
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 18ac3eb46a6eba46fa6b85a2ee6aab5408a01585

# neptune: CopyDBClusterParameterGroup onto a held name returns a non-AWS error message — "Cluster Parameter group <name> already exists" instead of "Parameter group <name> already exists"

> _Note: this issue was identified against the code base at commit `18ac3eb46a6eba46fa6b85a2ee6aab5408a01585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyDBClusterParameterGroup

## Description
Cause 1 of 1: the DBParameterGroupAlreadyExists refusal that CopyDBClusterParameterGroup raises when the target identifier is already held by an existing DB cluster parameter group carries emulator-authored wording rather than the wording AWS uses.

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json) binds CopyDBClusterParameterGroup to DBParameterGroupAlreadyExistsFault, errorKind client, httpError 400, awsQueryError code `DBParameterGroupAlreadyExists` (documentation: "A DB parameter group with the same name exists."). The model names the error but not its message text, so the message is recorded behavior only: the recording shows the Query-protocol fault serialized with Code `DBParameterGroupAlreadyExists` and Message `Parameter group <TargetDBClusterParameterGroupIdentifier> already exists`. Fixed text: `Parameter group ` ... ` already exists`; the single variable part is the target group name taken verbatim from the request (the same name the service reports back in DBParameterGroupNotFound-style messages). AWS uses this one message for both the cluster and the non-cluster parameter-group families — it does not qualify it with the word "Cluster".

Emulator: the error code and HTTP status are right, but the message reads `Cluster Parameter group <name> already exists` — the emulator prefixes the AWS fixed text with `Cluster `. Replay: `copying onto a held name answered ('DBParameterGroupAlreadyExists', 'Cluster Parameter group sim2real-nep-cphold-<id> already exists')` where the expected pair was `('DBParameterGroupAlreadyExists', 'Parameter group sim2real-nep-cphold-<id> already exists')` (the `sim2real-nep-cphold-<id>` portion is the per-run generated group name, not part of the requirement). Everything else in the check passes: the positive copy to a free name lands with the copied family, description and user parameter values, the refused copy leaves the holder group untouched, and the retried copy after deleting the holder succeeds — only the refusal's message text diverges.

Why: clients and tooling that branch on, log, or surface the refusal text — including assertions in CDK/CloudFormation diagnostics and SDK retry/branching helpers that string-match AWS fault messages — see wording no real AWS endpoint ever emits. An operator comparing emulator output with AWS output sees a spurious difference, and any test pinned to AWS's message fails against the emulator even though the operation's semantics are correct.

Fix: the CopyDBClusterParameterGroup handler's target-name collision check in the Neptune service crate (the code path that builds the DBParameterGroupAlreadyExists fault) must emit AWS's fixed text `Parameter group {name} already exists` with {name} substituted from TargetDBClusterParameterGroupIdentifier, dropping the `Cluster ` prefix. The same wording should be used by the sibling CreateDBClusterParameterGroup collision path so the two agree.

Traces: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected (assertion at check_neptune_copy_db_cluster_parameter_group_onto_existing_name_rejected.py line 116).

## Evidence
Failing check: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected [mismatch]

AssertionError: copying onto a held name answered ('DBParameterGroupAlreadyExists', 'Cluster Parameter group sim2real-nep-cphold-37997231187c already exists')

Expected (AWS): HTTP 400, Error.Code = "DBParameterGroupAlreadyExists", Error.Message = "Parameter group <target-group-name> already exists"
Actual (emulator): HTTP 400, Error.Code = "DBParameterGroupAlreadyExists", Error.Message = "Cluster Parameter group <target-group-name> already exists"

Only the message text diverges; the status and the error code match. Model reference: CopyDBClusterParameterGroup -> DBParameterGroupAlreadyExistsFault, httpError 400, awsQueryError code DBParameterGroupAlreadyExists.

## Steps to Reproduce
1. neptune CreateDBClusterParameterGroup DBClusterParameterGroupName=<source> DBParameterGroupFamily=neptune1.4 Description="sim2real copy source".
2. ModifyDBClusterParameterGroup on <source> setting neptune_slow_query_log_threshold=7000 (immediate) and neptune_streams_expiry_days=3 (pending-reboot).
3. neptune CreateDBClusterParameterGroup DBClusterParameterGroupName=<holder> DBParameterGroupFamily=neptune1.4 Description="sim2real cluster parameters that hold the name" — this group now holds the name.
4. neptune CopyDBClusterParameterGroup SourceDBClusterParameterGroupIdentifier=<source> TargetDBClusterParameterGroupIdentifier=<holder> TargetDBClusterParameterGroupDescription="sim2real copied cluster parameters".
5. Observe the ClientError: the Code is DBParameterGroupAlreadyExists (correct) but the Message is "Cluster Parameter group <holder> already exists" instead of AWS's "Parameter group <holder> already exists".
