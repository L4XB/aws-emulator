Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__rds-data.rds-resolver-context-result-mirrors-the-execute-statement-response appsync__rds-data.sql-tag-expression-in-table-position-rejected appsync__rds-data.sql-tag-injection-payloads-bind-as-literal-values
Issue-Key: appsync__rds-data.rds-resolver-context-result-mirrors-the-execute-statement-response|_statement_results#13|TypeError|parsed = json.loads(text)
Issue-Key: appsync__rds-data.sql-tag-expression-in-table-position-rejected|run#13|AssertionError|assert not control.get("errors"), f"the static-table delete returned errors: {control.get('errors')!r}"
Issue-Key: appsync__rds-data.sql-tag-injection-payloads-bind-as-literal-values|run#24|AssertionError|assert not note.get("errors"), f"the note insert returned errors: {note.get('errors')!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.rdsdata#RdsDataService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# appsync__rds-data: an RDS data source resolver hands ctx.result an already-parsed object instead of the JSON string of sqlStatementResults, so JSON.parse(ctx.result) throws SyntaxError "unexpected token: 'object'"

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement (AppSync RDS data source resolver ctx.result)

## Description
Cause 1 of 1: for a resolver whose data source is an Amazon RDS (Data API) source, AppSync passes the invocation result into the response handler as a JSON STRING; the emulator passes a JavaScript object.
AWS: recorded behavior only (the Smithy model covers rds-data ExecuteStatement and the appsync control plane, not the resolver context; AWS documents this in the APPSYNC_JS RDS resolver reference). After createPgStatement(...) runs, ctx.result is a string containing the JSON document {"sqlStatementResults": [ { ... } ]}, one entry per statement, and each entry carries the members ExecuteStatement returns for the same SQL — records and columnMetadata plus numberOfRecordsUpdated (0) for a query, numberOfRecordsUpdated and generatedFields for DML. Because it is a string, the documented idiom is JSON.parse(ctx.result).sqlStatementResults[0]..., and returning ctx.result unchanged from a String-typed field yields that JSON text.
Emulator: ctx.result is handed over as a parsed object, so (a) a response handler doing `JSON.parse(ctx.result)` fails inside the resolver — the GraphQL reply is HTTP 200 with the field null and errors[0] = {errorType: 'SyntaxError', message: "unexpected token: 'object'"} — and (b) a pass-through handler that simply returns ctx.result serialises an object into the String-typed field, so the client receives a JSON object where AWS returns a JSON string (the check's json.loads of that field raised TypeError: the JSON object must be str, bytes or bytearray, not dict). The statement itself executes against the Data API; only the type of the value handed to the response handler diverges.
Why: every published AppSync RDS resolver begins its response handler with JSON.parse(ctx.result) (it is the form in AWS's own documentation and templates), so against this emulator EVERY such resolver fails at request time with a SyntaxError and resolves its field to null — no rows are returned and no DML result is reported, even though the SQL ran. A resolver written the other way round (relying on the object) would then break against real AWS. Everything downstream of the first resolver call in these flows — sql`` tag parameter binding, injection payloads binding as literal values, and the per-statement record/columnMetadata equivalence with ExecuteStatement — is left unverified.
Fix: the RDS data source invocation path in the appsync service crate, where the Data API response is placed into the resolver evaluation context — serialise the {"sqlStatementResults": [...]} document to a JSON string and bind THAT string as ctx.result (the APPSYNC_JS runtime must see a string value), keeping each entry's member set identical to the ExecuteStatement response for the same statement (records, columnMetadata when metadata is requested, numberOfRecordsUpdated, generatedFields).
Traces: appsync__rds-data.rds-resolver-context-result-mirrors-the-execute-statement-response, appsync__rds-data.sql-tag-expression-in-table-position-rejected, appsync__rds-data.sql-tag-injection-payloads-bind-as-literal-values.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: service appsync__rds-data 0/3 (0%), all 3 failed; none marked ALREADY FILED and none OWNED. All three share one root cause (the type of ctx.result for an RDS data source resolver):

[error] appsync__rds-data.rds-resolver-context-result-mirrors-the-execute-statement-response:
  File "...py", line 257, in _statement_results
    parsed = json.loads(text)
  TypeError: the JSON object must be str, bytes or bytearray, not dict
  (_statement_results is called on listing["data"]["listing"], the value of a String-typed field whose response handler is `return ctx.result;` — so the field came back as a dict where AWS returns the JSON text of {"sqlStatementResults": [...]}.)

[mismatch] appsync__rds-data.sql-tag-expression-in-table-position-rejected:
  AssertionError: the static-table delete returned errors: [{'path': ['removePart'], 'message': "unexpected token: 'object'", 'errorType': 'SyntaxError', 'locations': [{'line': 1, 'column': 22}], 'data': None, 'errorInfo': None}]
  Its resolver response handler is `return JSON.parse(ctx.result).sqlStatementResults[0].numberOfRecordsUpdated;` over sql`DELETE FROM parts WHERE id = ${ctx.args.id}` — i.e. the control leg with a static table name, which must simply succeed and count the deleted rows.

[mismatch] appsync__rds-data.sql-tag-injection-payloads-bind-as-literal-values:
  AssertionError: the note insert returned errors: [{'path': ['addNote'], 'message': "unexpected token: 'object'", 'errorType': 'SyntaxError', 'locations': [{'line': 1, 'column': 25}], 'data': None, 'errorInfo': None}]
  Same JSON.parse(ctx.result) idiom.

The SyntaxError text "unexpected token: 'object'" is the JS engine reporting that JSON.parse was handed a non-string, which pins the cause to the type of ctx.result rather than to the SQL or the Data API: in all three checks the Aurora PostgreSQL Serverless v2 cluster, the Data API probe, the CREATE TABLE/INSERT seeding through rds-data ExecuteStatement, the IAM resolver role and the GraphQL API/schema/resolvers were all created and ran successfully before the failing field. Per-run cluster names, ARNs, hosts and ids above are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the three checks appsync__rds-data.rds-resolver-context-result-mirrors-the-execute-statement-response, appsync__rds-data.sql-tag-expression-in-table-position-rejected and appsync__rds-data.sql-tag-injection-payloads-bind-as-literal-values.
2. Equivalently by hand: create an Aurora PostgreSQL Serverless v2 cluster with EnableHttpEndpoint and a managed master secret; through rds-data ExecuteStatement create `parts (id int primary key, label text not null, qty int not null)` and insert a few rows; create a GraphQL API with an AMAZON_RELATIONAL_DATABASE data source over that cluster/secret and a role granting rds-data:ExecuteStatement + secretsmanager:GetSecretValue.
3. Attach an APPSYNC_JS 1.0.0 resolver whose request handler is `return createPgStatement(sql`SELECT id, label, qty FROM parts ORDER BY id`);` and whose response handler is `return ctx.result;` on a String-typed field. Query it: the field must come back as a JSON STRING that json.loads/JSON.parse accepts and whose only key is sqlStatementResults; the emulator returns a JSON object (dict).
4. Attach a second resolver whose response handler is `return JSON.parse(ctx.result).sqlStatementResults[0].numberOfRecordsUpdated;` over a DML statement (e.g. sql`DELETE FROM parts WHERE id = ${ctx.args.id}`) and call it: it must return the affected-row count; the emulator answers 200 with the field null and errors[0] = {errorType: 'SyntaxError', message: "unexpected token: 'object'"}.
5. Confirm the parity the first check then asserts: the single sqlStatementResults entry has exactly the member set ExecuteStatement returns for the same SQL (records and columnMetadata with includeResultMetadata for a query, numberOfRecordsUpdated 0; numberOfRecordsUpdated and generatedFields for DML), with identical records and per-column metadata values.
