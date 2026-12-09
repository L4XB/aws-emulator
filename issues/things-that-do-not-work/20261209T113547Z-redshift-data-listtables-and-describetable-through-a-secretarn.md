Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift-data.catalog-reads-through-a-wrong-password-secret-rejected-until-corrected
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data.catalog-reads-through-a-wrong-password-secret-rejected-until-corrected|_refused#28|AssertionError|raise AssertionError(f"the call should have been refused, it answered {answer!r}")
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# redshift-data: ListTables and DescribeTable through a SecretArn holding the wrong password succeed instead of being refused with ValidationException 'FATAL: password authentication failed for user "<user>"'

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTables

## Description
One net-new root cause in the Redshift Data API's secret-based authentication.

=== Cause 1 of 1: the password stored in the Secrets Manager secret named by SecretArn is never verified, so catalogue reads authenticated by a wrong-password secret are answered instead of refused ===
AWS: Smithy (com.amazonaws.redshiftdata#RedshiftData): ListTables and DescribeTable both take SecretArn (the ARN of a Secrets Manager secret holding the database credentials) and both model ValidationException with httpError 400. When the secret's username exists but its password is not that user's password, the Data API's connection attempt is rejected by the database itself and the operation is refused with HTTP 400, error code ValidationException, and the database's own authentication-failure text surfaced as the error message: fixed text `FATAL: password authentication failed for user "` ... `"`, with the quoted value taken from the `username` field of the secret the request named (here the warehouse admin user). The recorded behavior the check asserts is exactly that triple — (ValidationException, 400, 'FATAL: password authentication failed for user "<username>"') — for both ListTables and DescribeTable, and it is required to persist until the secret's value is corrected: after PutSecretValue writes the correct password, the identical calls must return the same catalogue they return through a correct secret.
Emulator: both calls answer HTTP 200 with the real catalogue. ListTables(SecretArn=<wrong-password secret>, SchemaPattern='public', TablePattern=<table>) returned Tables == [{'name': '<table>', 'type': 'TABLE', 'schema': 'public'}] — byte-for-byte what the correct secret returns — and DescribeTable is answered the same way. The secret is resolved (it exists, and its username matches), but its password is not compared against the warehouse's credentials at all, so any secret naming an existing user authenticates.
Why: a client relying on AWS's behavior treats the SecretArn path as authenticated. On the emulator a stale, rotated-away or simply wrong secret keeps reading the catalogue, so (a) credential-rotation and credential-failure handling cannot be tested — the retry/alarm path that AWS reaches with ValidationException 400 is never taken, and code that distinguishes an auth failure from a missing table is dead; (b) a negative test that asserts a wrong secret is rejected passes against AWS and fails against the emulator; (c) the emulator presents no authentication boundary for secret-based Data API access at all, which misrepresents the security semantics of the API surface being emulated.
Fix: the SecretArn credential-resolution step shared by the redshift-data handlers (ListTables, DescribeTable, and every other operation that accepts SecretArn) and the warehouse connection it feeds in this service's state: after fetching the secret's `username`/`password` it must authenticate that pair against the target warehouse's stored admin credentials and, on mismatch, refuse with ValidationException / HTTP 400 carrying the database's password-authentication-failure message for that username, re-reading the secret's current value on each call so a corrected secret heals the same calls.
Traces: behavioral check redshift-data.catalog-reads-through-a-wrong-password-secret-rejected-until-corrected.

Not covered by the open issues on this service: 20261209T094056Z-redshift-data-api-catalogue-and-statement-metadata-reads.md concerns the CONTENT of successful catalogue/metadata answers (ResultRows, ListDatabases contents, isSigned/isCaseSensitive, ResultSize) and 20261209T094824Z-redshift-data-getstatementresult-columnmetadata-omits-schemaname-and-tablename.md concerns result column metadata; 20261207T172654Z-redshift-data-api-a-statement-run-as-a.md concerns DbUser (not SecretArn) resolution for ExecuteStatement. None of them makes a wrong-password secret refuse a catalogue read.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 (94/103 passed). Failing check redshift-data.catalog-reads-through-a-wrong-password-secret-rejected-until-corrected, [mismatch]:

  File "check_redshift_data_catalog_reads_through_a_wrong_password_secret_rejected_until_corrected.py", line 191, in run
    got = _refused(lambda: listing(wrong))
  AssertionError: the call should have been refused, it answered [{'name': 'ledger_99b5a2395037', 'type': 'TABLE', 'schema': 'public'}]

What ran first and PASSED: redshift-serverless CreateNamespace(adminUsername=ledgerowner, adminUserPassword=<pw>) + CreateWorkgroup -> AVAILABLE; two Secrets Manager secrets created, one holding {username: ledgerowner, password: <pw>} ('right') and one holding {username: ledgerowner, password: <different pw>} ('wrong'); redshift-data ExecuteStatement(SecretArn=right) CREATE TABLE -> FINISHED; ListTables(SecretArn=right) == [{'name': <table>, 'schema': 'public', 'type': 'TABLE'}] and DescribeTable(SecretArn=right) == the two declared columns.

Then, for SecretArn=wrong:
  Expected (AWS/recorded): ClientError with Error.Code 'ValidationException', ResponseMetadata.HTTPStatusCode 400, Error.Message 'FATAL: password authentication failed for user "ledgerowner"' — for ListTables AND for DescribeTable.
  Actual (emulator): HTTP 200. ListTables returned [{'name': 'ledger_99b5a2395037', 'type': 'TABLE', 'schema': 'public'}]; no exception raised.

Message anatomy: fixed text 'FATAL: password authentication failed for user "' + '"'; the only variable part is the username read from the request's secret ('ledgerowner' in this run). The table name 'ledger_99b5a2395037', the generated namespace/workgroup names and the passwords are per-run values, not requirements; the requirement is that any SecretArn whose password does not match the target warehouse user's password is refused with that status/code/message, and that the same calls succeed again once PutSecretValue corrects the secret.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. redshift-serverless CreateNamespace(namespaceName=<ns>, dbName=ledgerdb, adminUsername=ledgerowner, adminUserPassword=<good-pw>) and CreateWorkgroup(workgroupName=<wg>, namespaceName=<ns>, baseCapacity=8); poll GetWorkgroup until status AVAILABLE.
3. secretsmanager CreateSecret 'right' with SecretString {"username":"ledgerowner","password":"<good-pw>"} and CreateSecret 'wrong' with SecretString {"username":"ledgerowner","password":"<other-pw>"}.
4. redshift-data ExecuteStatement(WorkgroupName=<wg>, Database=ledgerdb, SecretArn=<right>, Sql='create table <t> (item_code varchar(16), amount bigint)'); poll DescribeStatement to FINISHED.
5. redshift-data ListTables(WorkgroupName=<wg>, Database=ledgerdb, SecretArn=<right>, SchemaPattern='public', TablePattern='<t>') — returns the table (this works).
6. Repeat step 5 with SecretArn=<wrong>: the emulator answers HTTP 200 with the same Tables list. AWS refuses with ValidationException / 400 / 'FATAL: password authentication failed for user "ledgerowner"'.
7. redshift-data DescribeTable(WorkgroupName=<wg>, Database=ledgerdb, SecretArn=<wrong>, Schema='public', Table='<t>') — same divergence.
8. secretsmanager PutSecretValue on <wrong> with the correct password, then repeat steps 6-7: they must now return the same catalogue the correct secret returns.
9. Re-replay behavioral check redshift-data.catalog-reads-through-a-wrong-password-secret-rejected-until-corrected to confirm a fix.
