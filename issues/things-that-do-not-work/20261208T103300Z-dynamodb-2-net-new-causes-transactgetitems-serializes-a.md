Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.transact-get-items-multi-table dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order dynamodb.delete-table-arn-over-1024-chars-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.transact-get-items-multi-table|run#11|AssertionError|assert responses[2] == {}, (
Issue-Key: dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity|run#8|AssertionError|assert alone["Responses"] == [{}], f"a Get of a missing key returned {alone['Responses']!r}"
Issue-Key: dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order|run#17|AssertionError|assert not wrong, f"{len(wrong)} response(s) did not match their get, first: {wrong[:3]!r}"
Issue-Key: dynamodb.delete-table-arn-over-1024-chars-rejected|run#17|AssertionError|assert message.endswith(
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# dynamodb: 2 net-new causes — TransactGetItems serializes a not-found slot as {"Item": {}} instead of an item-less ItemResponse, and DeleteTable's over-long ARN table segment is refused with the wrong constraint clauses

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
THIS BUNDLE CONTAINS 2 CAUSES.

Two independent dynamodb defects found by the behavioral suite. Cause 1 is a 200-response serialization fault on TransactGetItems; Cause 2 is a 400 ValidationException message fault on DeleteTable. They share the service token `dynamodb` and are bundled for that reason only — each must be closed on its own.

Cause 1 of 2: TransactGetItems emits `Item` as an empty map for a Get whose key is NOT PRESENT in the table, instead of omitting the member.
AWS: Smithy (dynamodb-20120810) — TransactGetItemsOutput.Responses targets ItemResponseList (@length min 1, max 100) of ItemResponse; ItemResponse is `structure { Item: AttributeMap }` with Item OPTIONAL (not @required, no @default). TransactGetItemsOutput.Responses documentation: "If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map." So a Get that resolves to no stored item is answered with HTTP 200 and that position in `Responses` serialized as exactly `{}` — the `Item` key is absent from the JSON object. The count and request-order of `Responses` are correct in the emulator and must not change; only the per-element presence of `Item` is wrong. No error is involved: status 200, no error code.
Emulator: every ItemResponse always carries an `Item` member. A Get of a key with no stored item yields `{"Item": {}}` where AWS yields `{}`. Replay output: `AssertionError: a Get of a missing key returned [{'Item': {}}]`; `AssertionError: missing key on table_a must resolve to an empty slot, not an error, got {'Item': {}}`; and over a 100-action transaction `AssertionError: 97 response(s) did not match their get, first: [(98, {'Item': {}}), (97, {'Item': {}}), (96, {'Item': {}})]` — i.e. exactly the 97 slots whose keys were absent diverge, while the 3 slots holding stored items are served correctly.
Why: presence of `Item` is the ONLY signal a client has to tell "this key resolved to nothing" from "this key resolved to an item". SDKs expose the member as optional (`item()` present/absent, `hasItem()`-style probes, Python's `"Item" in response["Responses"][i]`), so code that branches on presence takes the found branch for an absent key and then reads attributes out of an empty map, producing silent nulls/defaults instead of the not-found path. In a multi-table or positional pairing of `TransactItems` to `Responses`, every position looks retrieved, so an absent item is indistinguishable from a present one.
Fix: the TransactGetItems response serializer/handler in the dynamodb service crate — build each ItemResponse with `Item` UNSET (omit the key) whenever that transact item resolved to no attributes, deciding it per element over the whole `Responses` list rather than for the array as a whole. The element count, the request ordering and the populated `Item` of slots that DID resolve must be preserved.
Related: open issue 20261208T001927Z-dynamodb-transactgetitems-emits-an-empty-item-member-instead.md describes the same serialization fault reached through PROJECTION that resolves to nothing on an EXISTING item (wire corpus). The replay report leaves these three behavioral checks unowned — no open issue carries their replay keys — and they exercise the plain missing-key path (no ProjectionExpression at all), including the multi-table and 100-action shapes. Fixing the serializer element-wise should close both; this cause is filed with its own check ids so it is verifiable.
Traces (failing check ids): dynamodb.transact-get-items-multi-table, dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity, dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order.

Cause 2 of 2: DeleteTable refused for an over-long ARN table segment reports AWS's full ARN-format constraint enumeration instead of the single violated clause.
AWS: recorded behavior only — Smithy (dynamodb-20120810) constrains DeleteTable.TableName by shape alone (target com.amazonaws.dynamodb#TableArn, @required, @length min 1 max 1024, no @pattern; modeled errors InternalServerError / InvalidEndpointException / LimitExceededException / ResourceInUseException / ResourceNotFoundException), so the ARN table-segment rule and its wording come from the recording. The suite establishes a two-step ladder on the SAME member. (a) A TableName of 1025 characters fails the modeled @length bound: 400 ValidationException, message `1 validation error detected: Value '<rejected value>' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024`. The emulator already serves this correctly. (b) A TableName of exactly 1024 characters that IS a well-formed table ARN (`arn:<partition>:dynamodb:<region>:<account>:table/<table>`) but whose <table> segment exceeds 255 characters passes the 1024 bound and is refused for that one violation only: 400 ValidationException, message `1 validation error detected: Value '<rejected value>' at 'tableName' failed to satisfy constraint: Table name of ARN must have length less than or equal to 255`. Fixed text: the prefix `1 validation error detected: Value '`, the clause `' at 'tableName' failed to satisfy constraint: ` and the single sentence `Table name of ARN must have length less than or equal to 255`. The variable parts are the member path (`tableName`, the input member being validated) and the rejected value, echoed verbatim from the request; the 255 is the literal bound AWS states. The ARN in the check is built to length by padding, so its particular characters, region and account are that run's values, not part of the requirement. After the two refusals the table is untouched and still ACTIVE, and DeleteTable by its real ARN then succeeds and describes the same TableName — the emulator serves those parts correctly.
Emulator: same HTTP 400 and same ValidationException class, with the correct prefix and echoed value, but the constraint sentence is replaced by the FULL ARN-format enumeration. The reported message ends `...gth less than or equal to 255, Resource name must have length greater than or equal to 3, Resource name must satisfy regular expression pattern: [a-zA-Z0-9_.-]+` — i.e. two further clauses (the >=3 resource-name length clause and the resource-name pattern clause) are appended for constraints the value does not violate, and the one clause AWS emits is not rendered as `Table name of ARN must have length less than or equal to 255`. Replay output: `AssertionError: a 1024-character TableName gave the message ending 'gth less than or equal to 255, Resource name must have length greater than or equal to 3, Resource name must satisfy regular expression pattern: [a-zA-Z0-9_.-]+'`.
Why: the message is the only place the refusal says WHAT about the value was rejected. A client, CLI user or support tool reading it is told the resource name is also too short and also violates the character-set pattern, when neither is true for a well-formed padded ARN — so a retry that "fixes" the character set or lengthens the name keeps being refused, and any code or fixture matching AWS's single-clause sentence fails on every such refusal. Emitting the whole enumeration also erases the distinction between a malformed ARN (wrong resourceType/resourceName form, where AWS DOES emit the full `Valid ARN format is '...'` sentence) and a well-formed ARN whose table segment is merely too long.
Fix: the DeleteTable input-validation path for ARN-form TableName values — the validator that classifies an ARN-shaped TableName and renders its ValidationException message must report only the clause(s) the value actually violates, selecting the `Table name of ARN must have length less than or equal to 255` sentence for an over-long table segment on an otherwise well-formed table ARN, rather than always emitting the full ARN-format clause list. The 1024-character @length check that precedes it already behaves correctly and must keep its precedence. The same classifier is reached from DescribeTable, so fix it where the ARN-form table-name check is shared.
Related: open issue 20261205T232540Z-dynamodb-describetable-arn-form-validationexception-reports-the-wrong.md is the INVERSE wording defect on DescribeTable (a stream ARN where a table ARN belongs: the emulator emitted a too-short clause where AWS emits the full ARN-format sentence). Open issues 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md, 20261203T221437Z-dynamodb-4-net-new-causes-request-validation-refusal.md, 20261206T233802Z-dynamodb-5-net-new-causes-validationexception-messages-carry.md and 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md cover other ValidationException wording families on other operations. None carries this check's replay key and none names DeleteTable's over-long ARN table segment, so this cause is net-new and must be closed on its own.
Traces (failing check id): dynamodb.delete-table-arn-over-1024-chars-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2425/2506 passed; 80 failing checks, of which 76 are marked OWNED by an existing open issue. The 4 remaining failures are all listed under the `### dynamodb` heading and are the grounding for the two causes below.

Cause 1 — TransactGetItems not-found slot. Status 200 -> 200 in every case; no error code or status is involved, only the response body.

  check dynamodb.transact-get-items-multi-table
    Two tables each holding pk="x"; TransactItems = [Get(table_a, pk=x), Get(table_b, pk=x), Get(table_a, pk="does-not-exist")].
    slots 0 and 1 resolve correctly (src=a and src=b, right table, right order).
    expected Responses[2]: {}
    actual   Responses[2]: {'Item': {}}
    AssertionError: missing key on table_a must resolve to an empty slot, not an error, got {'Item': {}}

  check dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity
    TransactItems = [Get(table, pk="missing")], ReturnConsumedCapacity=TOTAL.
    expected Responses: [{}]
    actual   Responses: [{'Item': {}}]
    AssertionError: a Get of a missing key returned [{'Item': {}}]
    (The check fails at this first assertion, so the later ConsumedCapacity assertions — 2.0 read units per Get including a missing one, no WriteCapacityUnits on a transactional read, and no GlobalSecondaryIndexes/LocalSecondaryIndexes entries under INDEXES on an index-less table — were never reached and are not claimed here either way.)

  check dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order
    Table with 3 stored slots (7, 50, 99) out of keys 99..0; 100 Gets in descending-key order.
    The empty-TransactItems refusal and the one-Get transaction both pass; the 100-Get transaction returns 100 responses in request order.
    expected: the 3 slots whose keys are stored carry their populated Item; the other 97 slots are exactly {}
    actual:   those 97 slots are {'Item': {}}
    AssertionError: 97 response(s) did not match their get, first: [(98, {'Item': {}}), (97, {'Item': {}}), (96, {'Item': {}})]

  Model evidence (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): smithy_query shape=ItemResponse -> structure with exactly one member, `Item` -> AttributeMap, OPTIONAL (no @required, no @default); shape=ItemResponseList -> list of ItemResponse, @length min 1 max 100; operation=TransactGetItems output -> {ConsumedCapacity: ConsumedCapacityMultiple, Responses: ItemResponseList}. The requirement is STRUCTURAL — the member must be omitted — not a value, so the emulator must not synthesize an empty AttributeMap for `Item`.

Cause 2 — DeleteTable ARN-form over-long table segment. Status 400 -> 400 and error code ValidationException -> ValidationException both already match; the sole divergence is the message's constraint clause.

  check dynamodb.delete-table-arn-over-1024-chars-rejected
    Step (a), TableName padded to 1025 characters: PASSES — 400 ValidationException ending "' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024".
    Step (b), TableName a well-formed table ARN padded to exactly 1024 characters (prefix arn:aws:dynamodb:<region>:<account>:table/ plus a table segment of 't' characters, so the segment is ~968 characters: longer than 255, longer than 3, and fully inside [a-zA-Z0-9_.-]+):
      expected message ending: "' at 'tableName' failed to satisfy constraint: Table name of ARN must have length less than or equal to 255"
      actual   message ending: "gth less than or equal to 255, Resource name must have length greater than or equal to 3, Resource name must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"
      AssertionError: a 1024-character TableName gave the message ending 'gth less than or equal to 255, Resource name must have length greater than or equal to 3, Resource name must satisfy regular expression pattern: [a-zA-Z0-9_.-]+'
    The message prefix "1 validation error detected: Value '" and the echoed rejected value are correct; the constraint sentence is not. Two clauses are appended for constraints the value does not violate.
    The ARN's region, account and padded table segment are this run's generated values filling the template; the requirement is the clause text plus the verbatim echo of whatever value the request sent.

  Model evidence: smithy_query operation=DeleteTable -> input {TableName: target com.amazonaws.dynamodb#TableArn, required, length min 1 max 1024}; errors InternalServerError(500) / InvalidEndpointException(421) / LimitExceededException(400) / ResourceInUseException(400) / ResourceNotFoundException(400). smithy_query shape=TableArn -> string, @length 1..1024, NO @pattern. The 1024 bound is modeled; the 255-character table-segment rule inside an ARN and its message wording are recorded behavior only.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1).

Cause 1 — TransactGetItems not-found slot (checks dynamodb.transact-get-items-multi-table, dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity, dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order):
1. Create a PAY_PER_REQUEST table keyed pk (S) and wait for ACTIVE. PutItem a single item at pk="present".
2. Call TransactGetItems with TransactItems=[{Get:{TableName:<table>, Key:{pk:{S:"missing"}}}}]. Assert HTTP 200 and Responses == [{}] — the one element must be a bare empty JSON object with NO "Item" key. The emulator returns [{"Item": {}}].
3. Call TransactGetItems with both Gets, present then missing. Assert Responses == [{"Item": <the stored item>}, {}] — the populated slot keeps its Item, the absent one has none.
4. Multi-table: create a second table with the same schema, put pk="x" in each, then TransactGetItems over [Get(a,x), Get(b,x), Get(a,"does-not-exist")]. Assert slots 0 and 1 resolve against their own table in request order and slot 2 == {}.
5. Scale: store items at 3 of 100 keys and issue 100 Gets in descending-key order. Assert 100 responses in request order, the 3 stored keys carrying their populated Item and the other 97 serialized as exactly {}. The emulator diverges on precisely those 97.
6. Regression guard for the fix: a Get that DOES resolve must still carry its fully populated Item member, and the element count and request ordering of Responses must not change.

Cause 2 — DeleteTable ARN-form over-long table segment (check dynamodb.delete-table-arn-over-1024-chars-rejected):
7. Create a PAY_PER_REQUEST table keyed pk (S), wait for ACTIVE, and keep its TableArn from the CreateTable response.
8. Build prefix = "arn:aws:dynamodb:<region>:<account>:table/" and pad it with a repeated allowed character to exactly 1025 characters. Call DeleteTable with that as TableName. Assert 400 ValidationException whose message starts "1 validation error detected: Value '" and ends "' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024". This already passes and must keep passing — the modeled 1024 length check must retain precedence over the ARN-form check.
9. Pad the same prefix to exactly 1024 characters and call DeleteTable with it. Assert 400 ValidationException whose message starts with the same prefix, echoes the submitted value verbatim, and ends "' at 'tableName' failed to satisfy constraint: Table name of ARN must have length less than or equal to 255" — that one clause and nothing more. The emulator instead appends "Resource name must have length greater than or equal to 3, Resource name must satisfy regular expression pattern: [a-zA-Z0-9_.-]+".
10. Assert DescribeTable on the real table still reports TableStatus ACTIVE — neither refused delete may touch state.
11. Call DeleteTable with the real TableArn; assert it succeeds and TableDescription.TableName is the table's name, then wait for the table to be gone and assert DescribeTable answers ResourceNotFoundException with a message starting "Requested resource not found: Table: " and ending " not found".
12. Do not regress the malformed-ARN path: an ARN whose resource portion is not a bare table resource (e.g. a stream ARN) must still report AWS's full "Valid ARN format is 'arn:<awsPartition>:<vendor>:<region>:<subscriber>:resourceType/resourceName', where ..." sentence — see open issue 20261205T232540Z-dynamodb-describetable-arn-form-validationexception-reports-the-wrong.md.

13. Both causes must pass before closing.
