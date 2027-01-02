Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__rds-data.sql-tag-expression-in-table-position-rejected
Issue-Key: appsync__rds-data.sql-tag-expression-in-table-position-rejected|run#22|AssertionError|assert got == ("400 Bad Request", expected), f"the table-parameter delete was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.rdsdata#RdsDataService
Issue-Commit: 6c6453d24b4007058d28a205c895ae37559bed86

# appsync__rds-data: a bound sql-template parameter in the table position is refused with the raw named-parameter marker ":" instead of PostgreSQL's positional placeholder "$1" in the syntax-error message

> _Note: this issue was identified against the code base at commit `6c6453d24b4007058d28a205c895ae37559bed86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
One cause.

Cause 1 of 1: the database syntax error the RDS Data API relays for a statement whose table position is a BOUND parameter names the wrong offending token. Failing check: appsync__rds-data.sql-tag-expression-in-table-position-rejected.

AWS: an AppSync APPSYNC_JS resolver built with `sql` / `createPgStatement` from `@aws-appsync/utils/rds` sends every `${...}` interpolation as a BOUND PARAMETER, never as SQL text (https://docs.aws.amazon.com/appsync/latest/devguide/resolver-reference-rds-js.html). Smithy: rds-data ExecuteStatement (POST /Execute) models BadRequestException and DatabaseErrorException at HTTP 400, each carrying the database's own error text in `message`; the AppSync resolver surfaces that refusal to the GraphQL client as errorType "400 Bad Request" and message "RDSHttp:" followed by the compact JSON object {"message":<database text>} (recorded behavior only for the RDSHttp wrapper; the model states only the 400 error classes). Because the Data API binds named parameters by rewriting them into PostgreSQL positional placeholders, PostgreSQL parses `DELETE FROM $1 WHERE id = $2` and names the PLACEHOLDER in its syntax error. The message's fixed text is `ERROR: syntax error at or near "<token>"; Position: <n>; SQLState: 42601`; its variable parts are taken from the request and the parse: <token> is the offending token as PostgreSQL sees it AFTER parameter binding — `$1` for the first bound parameter of the statement — and <n> is the 1-based character offset of that token in the statement (for the recorded `DELETE FROM ${table} WHERE id = ${id}` that is len("DELETE FROM ")+1 = 13; 13 is a value of this request, not part of the template). SQLState 42601 (syntax_error) is fixed for this error class.

Emulator: the status, the error class, the RDSHttp wrapper, the Position and the SQLState are all right, but the quoted token is the RAW named-parameter marker rather than the bound placeholder. Replay observed errorType "400 Bad Request" with message 'RDSHttp:{"message":"ERROR: syntax error at or near \":\"; Position: 13; SQLState: 42601"}' where AWS words it 'RDSHttp:{"message":"ERROR: syntax error at or near \"$1\"; Position: 13; SQLState: 42601"}'. That is, the statement is parsed (and the error worded) BEFORE named parameters are substituted, so the parser trips over the `:` of the `:name` marker instead of over the `$N` placeholder the real Data API hands PostgreSQL.

Why: a client relying on AWS's behavior reads the offending token to locate WHICH bound parameter broke the statement — `$1` identifies the first parameter, so a resolver or an application can map the failure back to the interpolation that produced it. The emulator's `":"` names no parameter at all and, worse, implies the statement text itself contains a stray colon, which points a developer at a SQL-text bug rather than at a parameter used in a position PostgreSQL does not allow a parameter. Any assertion or log-scrape on the relayed database message diverges.

Fix: the rds-data ExecuteStatement handler's parameter-binding/statement-parse stage — substitute the request's named parameters into PostgreSQL positional placeholders (`$1`, `$2`, ... in first-occurrence order) before the statement is parsed, and word the relayed syntax error from that substituted statement so the quoted token and Position refer to the placeholder. The AppSync side's `RDSHttp:` wrapping and the 400 Bad Request errorType already match and need no change. Not covered by the open rds-data issues 20261023T045849Z-rds-data-skips-resource-secret-and-transaction-preconditions.md (resource/secret/transaction preconditions) or 20261107T062403Z-rds-data-a-terminated-transaction-is-forgotten-so.md (terminated transactions).

Traces: appsync__rds-data.sql-tag-expression-in-table-position-rejected — the static-table control delete, the row-state reads through the Data API and the post-refusal delete in the same check all pass, so only the wording of the refusal diverges.

## Evidence
Check appsync__rds-data.sql-tag-expression-in-table-position-rejected, assertion at line 288:
  assert got == ("400 Bad Request", expected)
Expected (real AWS): ('400 Bad Request', 'RDSHttp:{"message":"ERROR: syntax error at or near \"$1\"; Position: 13; SQLState: 42601"}')
Actual (emulator):   ('400 Bad Request', 'RDSHttp:{"message":"ERROR: syntax error at or near \":\"; Position: 13; SQLState: 42601"}')
Fixed text of the message class: 'ERROR: syntax error at or near "<token>"; Position: <n>; SQLState: 42601'. Variable parts: <token> = the offending token after parameter binding ($1 for the first bound parameter), <n> = its 1-based offset in the statement (13 for `DELETE FROM ${table} WHERE id = ${id}`, i.e. len('DELETE FROM ')+1). Everything else in the response — HTTP 400, errorType '400 Bad Request', the 'RDSHttp:' prefix, the single-error array, the null `removeFrom` field and the unchanged table — already matches.

## Steps to Reproduce
1. Stand up an Aurora PostgreSQL cluster with the Data API enabled and a table `parts (id int primary key, label text not null, qty int not null)`.
2. Create an AWS_IAM GraphQL API with a RELATIONAL_DATABASE (RDS_HTTP_ENDPOINT) data source over that cluster and an APPSYNC_JS resolver for `Mutation.removeFrom(table: String!, id: Int!)` whose request is `createPgStatement(sql`DELETE FROM ${ctx.args.table} WHERE id = ${ctx.args.id}`)`.
3. POST `mutation($t: String!, $i: Int!) { removeFrom(table: $t, id: $i) }` with {"t": "parts", "i": 1}.
4. Observe the single GraphQL error: errorType is '400 Bad Request' (correct) but the message quotes the offending token as ":" instead of "$1".
5. Replay: appsync__rds-data.sql-tag-expression-in-table-position-rejected.
