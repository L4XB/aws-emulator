Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__redshift-data.role-tag-db-group-join-without-join-group-permission-rejected
Issue-Key: iam__redshift-data.role-tag-db-group-join-without-join-group-permission-rejected|_as_admin#19|AssertionError|assert done["Status"] == "FINISHED", f"{sql!r} ended {done['Status']!r}: {done.get('Error')!r}"
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# iam__redshift-data: CREATE USER ... PASSWORD DISABLE is rejected as a syntax error, so no IAM-federated database user can be provisioned

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1 — the SQL engine does not implement the CREATE USER DDL, including the PASSWORD DISABLE form used for IAM-federated logins.
AWS: `CREATE USER <name> PASSWORD DISABLE` creates a database user with no password that can only be signed in to through federated credentials (docs r_CREATE_USER.html); run through the Data API as the cluster admin the statement ends FINISHED, and the user is then usable as the target of GRANT/ALTER GROUP and as GetClusterCredentials' DbUser.
Emulator: the statement ends FAILED with Error `ERROR: syntax error at or near "user"` — the parser does not recognise the CREATE USER form, so the check's whole setup (create the federated user, add it to a DB group, then verify a role without join-group permission is refused) cannot even start.
Why: the entire IAM-to-database-user mapping flow is unreachable. A client following AWS's documented pattern — create the user with PASSWORD DISABLE, grant it group membership, then call GetClusterCredentials with a DbGroups scope — fails at step one with a syntax error, and the permission boundary that is supposed to refuse a role lacking joingroup is never exercised.
Fix: the SQL engine's statement parser/DDL layer behind ExecuteStatement — add the CREATE USER grammar (clear-text PASSWORD and PASSWORD DISABLE), the user row it writes, and its interaction with group membership. Same underlying parser gap as the CREATE USER cause filed under the redshift heading; this check additionally needs the PASSWORD DISABLE variant.
Traces: iam__redshift-data.role-tag-db-group-join-without-join-group-permission-rejected

## Evidence
Expected the admin statement to end FINISHED; got: 'create user tagreader password disable' ended 'FAILED': 'ERROR: syntax error at or near "user"'. The fixed text of the emulator's message is the generic parser error; the quoted token is the request's keyword.

## Steps to Reproduce
1. Create a provisioned Redshift cluster and wait for 'available'.
2. Through the Redshift Data API as the cluster admin, ExecuteStatement("create user tagreader password disable").
3. DescribeStatement reports Status 'FAILED' with Error 'ERROR: syntax error at or near "user"' instead of FINISHED.
Replay check iam__redshift-data.role-tag-db-group-join-without-join-group-permission-rejected.
