Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.put-rows-row-missing-a-required-column-rejected s3tables.put-rows-batch-with-one-mistyped-row-rejected-whole s3tables.put-rows-avro-writer-field-absent-from-the-table-rejected
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables.put-rows-row-missing-a-required-column-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: s3tables.put-rows-batch-with-one-mistyped-row-rejected-whole|run#17|AssertionError|assert code == "SchemaValidationException", f"the mistyped batch was refused with {code!r}"
Issue-Key: s3tables.put-rows-avro-writer-field-absent-from-the-table-rejected|run#20|AssertionError|assert message == expected, f"the file with an extra writer field was refused with {message!r}"
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3tables: 3 net-new PutRows schema-validation causes — a row omitting a required column is accepted, a mistyped row is refused with the wrong error code, and the Avro writer-field refusal is emulator-worded

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRows

## Description
PutRows validates a payload against the table's current Iceberg schema in three ways that diverge from AWS. All three live in the same decode-and-validate path of the PutRows handler (the per-row rule in `Columns::row` and `crate::state::cell_of`), so they are reported together for the one service, but they are THREE distinct causes and each must be closed.

Cause 1 of 3 — a row that omits a column the table declares `required: true` is ACCEPTED.
AWS: PutRows writes rows into a table whose Iceberg schema marks columns required; a row that carries no value for a required column does not match the table schema and the whole request is refused — none of its rows are buffered. Recorded behavior only for the error identity: the s3tables Smithy model binds PutRows to AccessDeniedException/BadRequestException/InternalServerErrorException/NotFoundException/ServiceUnavailableException/TooManyRequestsException and declares no SchemaValidationException shape, so the model does not describe this refusal; the recording shows AWS answering error code `SchemaValidationException` with the message `Row at index <index> does not match the table schema: a required column is missing or null`. Fixed text: `Row at index `, ` does not match the table schema: a required column is missing or null`. Variable part: `<index>` is the zero-based position, in the request's payload, of the first row that fails — taken from the request, never a constant.
Emulator: the request succeeds with HTTP 200 and body `{"acceptedRows": 3}` for a three-row newline-delimited-JSON payload whose last row omits the required column, and those rows go on to be committed. The handler states the rule it implements in a doc comment — "A column the row names no value for holds none, which is not a failure" — so required-ness is simply never consulted when a member is absent or null.
Why: a client that relies on AWS rejecting a schema-violating batch sees the batch accepted and later committed, so a table whose schema promises a non-null column ends up holding rows with that column null. The client never learns which row was bad, and the table's data silently contradicts its own schema.
Fix: the per-row validation of the PutRows handler — the required/nullability check that is missing from the column walk, plus the error channel needed to raise this refusal class with its own code and message.

Cause 2 of 3 — a row whose value has the wrong type is refused, but with the wrong error code (and message).
AWS: a row carrying a value of a type the column does not hold does not match the table schema; the whole batch is refused and no row is buffered. Recorded behavior only for the error identity (again not in the Smithy model): error code `SchemaValidationException`, message `Row at index <index> does not match the table schema: a value does not match its column's type`. Fixed text: `Row at index `, ` does not match the table schema: a value does not match its column's type`. Variable part: `<index>` is the zero-based index of the offending row in this request's payload.
Emulator: the batch IS refused — the three-row JSON payload whose middle row carries a string where the schema declares `long` is rejected — but the error code is `BadRequestException` (HTTP 400, the model's generic client error) rather than `SchemaValidationException`, and the message is this service's own sentence from `crate::state` rather than the row-indexed sentence above.
Why: clients branch on the error code: an SDK-generated `SchemaValidationException` handler never fires, a retry policy that treats a generic BadRequest differently takes the wrong branch, and the response carries no row index, so a client cannot locate the offending row to correct it.
Fix: the PutRows handler's error channel and its per-row type check — the refusal raised from `cell_of` must carry the schema-validation code and the row-indexed message instead of being funnelled into `bad_request`.

Cause 3 of 3 — the Avro writer-field refusal message is emulator-authored.
AWS: the PayloadFormat enum documents for AVRO that "Each field of the writer schema must match a column of the table", and a writer field naming no column is refused with `BadRequestException` (HTTP 400, as modeled) and the message `The request payload is invalid: The Avro writer schema does not match the table schema. Writer field `<field>` does not have the name of any column in the table. Remove the writer field, or rename it to the name of a column in the table, and then retry the request.` Fixed text: everything except `<field>`; the only variable part is the offending writer field's name, taken from the file's own writer schema, quoted in backticks.
Emulator: the error code is right but the message is this service's own sentence, `Each field of the payload must match a column of the table. The table has no column named <field>.` — a different wording, missing AWS's "The request payload is invalid:" prefix, the backtick-quoted field name, and the remediation sentence.
Why: a message is part of the contract clients log, match and surface to operators; a client asserting on, or a support flow keyed to, AWS's wording does not recognise this text, and the operator loses the remediation AWS states.
Fix: the message constant used by the PutRows unknown-column refusal (`crate::state::unknown_column_message`) for the Avro path.

Traces: s3tables.put-rows-row-missing-a-required-column-rejected (accepted with 200 acceptedRows:3); s3tables.put-rows-batch-with-one-mistyped-row-rejected-whole (refused with 'BadRequestException'); s3tables.put-rows-avro-writer-field-absent-from-the-table-rejected (refused with 'Each field of the payload must match a column of the table. The table has no column named priority.'). Handler: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_rows.rs lines 200-226 (the row rule, which refuses an unknown field and skips required-ness) and lines 548-550 (every decode failure mapped through `bad_request`). No open issue covers PutRows; the nearest s3tables issue, 20261227T135645Z-s3tables-a-table-bucket-created-by-a-cloudformation.md, is about ListTableBuckets and does not cover this.

## Evidence
Cause 1: PutRows (JSON) with table columns shipment_no(long, required), carrier(string), weight_kg(double) and a payload whose third row omits shipment_no.
  Expected: refusal, code 'SchemaValidationException', message 'Row at index 2 does not match the table schema: a required column is missing or null' (index 2 = the offending row of THIS payload), nothing committed.
  Actual: HTTP 200, {'acceptedRows': 3} — assertion 'the request was expected to be refused but was accepted: {... 'acceptedRows': 3}'.

Cause 2: PutRows (JSON) on the same schema with the middle row carrying shipment_no='seven-thousand-two'.
  Expected: code 'SchemaValidationException', message 'Row at index 1 does not match the table schema: a value does not match its column's type'.
  Actual: code 'BadRequestException' — assertion 'the mistyped batch was refused with 'BadRequestException''.

Cause 3: PutRows (AVRO) with an OCF whose writer schema adds field 'priority' that the table has no column for.
  Expected message: 'The request payload is invalid: The Avro writer schema does not match the table schema. Writer field `priority` does not have the name of any column in the table. Remove the writer field, or rename it to the name of a column in the table, and then retry the request.'
  Actual message: 'Each field of the payload must match a column of the table. The table has no column named priority.' (code BadRequestException was correct).

## Steps to Reproduce
1. CreateTableBucket, CreateNamespace, then CreateTable format=ICEBERG with metadata.iceberg.schema.fields = [{name: shipment_no, type: long, required: true}, {name: carrier, type: string}, {name: weight_kg, type: double}].
2. Cause 1: PutRows(tableARN, payloadFormat='JSON', payload=three NDJSON rows, the last one omitting shipment_no) — observe 200/acceptedRows instead of SchemaValidationException.
3. Cause 2: PutRows(tableARN, payloadFormat='JSON', payload=three NDJSON rows, the middle one with shipment_no as a string) — observe error code BadRequestException instead of SchemaValidationException.
4. Cause 3: PutRows(tableARN, payloadFormat='AVRO', payload=an Avro OCF whose writer schema carries an extra field 'priority') — observe the emulator's own message instead of AWS's.
5. Replay checks s3tables.put-rows-row-missing-a-required-column-rejected, s3tables.put-rows-batch-with-one-mistyped-row-rejected-whole and s3tables.put-rows-avro-writer-field-absent-from-the-table-rejected.
