Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.create-data-catalog-name-space-and-unicode-accepted-control-char-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.create-data-catalog-name-space-and-unicode-accepted-control-char-rejected|run#17|AssertionError|assert message2 == (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 09eb4c4ac205374f6ed6a1ec529b8367e4415339

# CreateDataCatalog pattern-violation message embeds the offending Name instead of AWS's value-less validation message

> _Note: this issue was identified against the code base at commit `09eb4c4ac205374f6ed6a1ec529b8367e4415339`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataCatalog

## Description
Cause 1 of 1: CreateDataCatalog's InvalidRequestException message for a Name that violates the modeled character pattern is rendered with the rejected value interpolated into it, where AWS renders the constraint-violation message without the value.

AWS: Smithy: CreateDataCatalog.Name targets CatalogNameString with @length min 1 / max 256 and @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$; the operation models InvalidRequestException (client, HTTP 400). Recorded behavior: a Name holding a control character below U+0020 (here U+0001) is refused with code InvalidRequestException and the message
  "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*"
Fixed text of that message: "<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Its variable parts are the error count, the lowercased member name taken from the request shape ('name'), and the pattern taken from the model. The rejected value is NOT part of the message for this error class — AWS omits it, i.e. it writes "Value at 'name'" and not "Value '<the name>' at 'name'". (The sibling refusal for a Name holding a space and non-ASCII letters, "DataCatalog name <name> is invalid.", DOES carry the value and the emulator already matches it, so the divergence is specific to the pattern-violation class.)

Emulator: returns InvalidRequestException (correct code) but with the value spliced in: "1 validation error detected: Value 'sim2real-cat-ctrl-afdf88febbc5\x01' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*". The name shown is this run's generated name; the defect is the presence of the "Value '<...>'" segment, not that particular string.

Why: a client that matches, logs or asserts on the constraint-violation message of CreateDataCatalog sees a different message from AWS's for the same request; and because the rejected value is echoed verbatim, the raw control characters that caused the rejection are reflected back into the error message and into client logs, which AWS deliberately avoids for pattern violations.

Fix: the CreateDataCatalog handler's input validation (the shared constraint-violation message formatter that builds the "N validation error detected: ..." text) must render the pattern-violation variant without the value segment, while leaving the length/other variants and the separate "DataCatalog name <name> is invalid." refusal unchanged.

Traces: athena.create-data-catalog-name-space-and-unicode-accepted-control-char-rejected (mismatch at the message2 assertion).

## Evidence
Check: athena.create-data-catalog-name-space-and-unicode-accepted-control-char-rejected
Assertion site: check_athena_create_data_catalog_name_space_and_unicode_accepted_control_char_rejected.py line 79

Expected (AWS), Error.Code = InvalidRequestException, HTTP 400:
  1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*

Actual (emulator), Error.Code = InvalidRequestException:
  1 validation error detected: Value 'sim2real-cat-ctrl-afdf88febbc5\x01' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*

AssertionError: unexpected CreateDataCatalog message for a control-character Name.

The same check's earlier assertions pass: the letters/digits/underscore/@/hyphen Name is accepted and echoed by GetDataCatalog and ListDataCatalogs, and the space+unicode Name is refused with InvalidRequestException and the message "DataCatalog name <name> is invalid.". Only the pattern-violation message diverges, and only by the interpolated value.

Model citation: smithy_query(operation="CreateDataCatalog") on com-amazonaws-athena-amazonathena.json -> Name: target CatalogNameString, required, length {min 1, max 256}, pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$; errors InvalidRequestException (client, 400), InternalServerException (server, 500).

## Steps to Reproduce
1. Call athena CreateDataCatalog with Name = any string that satisfies the length constraint but contains a character outside the modeled pattern, e.g. "my-catalog\u0001" (a trailing U+0001 control character), Type="GLUE", Parameters={"catalog-id": "<account-id>"}.
2. Observe the ClientError: Error.Code is InvalidRequestException (correct), but Error.Message is "1 validation error detected: Value '<the name you sent>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*".
3. AWS returns the same code with the message "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*" — no "Value '<...>'" segment.
4. Replay check athena.create-data-catalog-name-space-and-unicode-accepted-control-char-rejected to confirm.
