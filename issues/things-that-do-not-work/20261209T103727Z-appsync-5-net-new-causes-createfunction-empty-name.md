Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.create-function-name-length-bounds appsync.graphql-multi-operation-document-without-operation-name-rejected appsync.graphql-util-auth-type-names-each-caller-mode appsync.js-util-matches-requires-whole-string-match appsync.js-util-matches-malformed-pattern-returns-undefined
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.create-function-name-length-bounds|run#12|AssertionError|assert got == expected, f"an empty name: expected {expected!r}, got {got!r}"
Issue-Key: appsync.graphql-multi-operation-document-without-operation-name-rejected|run#20|AssertionError|assert (status, body) == (400, {"errors": [{
Issue-Key: appsync.graphql-util-auth-type-names-each-caller-mode|run#16|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: appsync.js-util-matches-requires-whole-string-match|run#19|AssertionError|assert verdicts == expected, (
Issue-Key: appsync.js-util-matches-malformed-pattern-returns-undefined|run#15|AssertionError|assert body == {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}}, (
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# appsync: 5 net-new causes — CreateFunction empty-name message, GraphQL request without operationName answered 200, util.authType() missing, and util.matches substring/malformed-pattern semantics

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Five independent AppSync divergences found by the behavioral sweep; all five are appsync-only and each must be closed separately.

Cause 1 of 5: CreateFunction with an empty name answers the wrong refusal message. Failing check: appsync.create-function-name-length-bounds.
AWS: Smithy (com-amazonaws-appsync-awsdeepdishcontrolplaneservice) CreateFunctionRequest$name -> ResourceName, @required, @length min 1 max 65536, @pattern ^[_A-Za-z][_0-9A-Za-z]*$; modeled error BadRequestException (httpError 400). AWS distinguishes two refusal classes on this member: a name that is present but outside the grammar/length (recorded: 65536 and 65537 'f' characters) is refused BadRequestException with the fixed text "The Function name is invalid. Please refer to the documentation for more details.", while a name that is absent/empty is refused BadRequestException with the distinct fixed text "Function Name not specified." Both messages are wholly fixed text with no variable parts. Status 400 in both cases; recorded behavior for the exact split of the two texts.
Emulator: for name="" it returns BadRequestException with "The Function name is invalid. Please refer to the documentation for more details." — the out-of-grammar message — instead of "Function Name not specified." (The over-length cases already answer correctly, so only the missing/empty-name branch is wrong.)
Why: a client that keys on the refusal text (or surfaces it to a user) cannot tell "you sent no name" from "the name you sent is not a legal GraphQL name", so remediation logic and user-facing messages are wrong for the most common authoring mistake.
Fix: CreateFunction's input validation in the appsync handler — add the empty/absent-name branch ahead of the grammar/length branch and give it its own message.

Cause 2 of 5: a GraphQL request that names no operation against a multi-operation document is answered 200 with a non-AWS error body. Failing check: appsync.graphql-multi-operation-document-without-operation-name-rejected.
AWS: recorded behavior only (the GraphQL data plane is not Smithy-modeled). POSTing {"query": <document with two named operations>} with no operationName to the API's GRAPHQL uri is refused unexecuted with HTTP 400 and body exactly {"errors":[{"errorType":"BadRequestException","message":"Missing operation name."}]}; the message and errorType are entirely fixed text. The sibling case (an operationName the document does not define) is refused HTTP 400 with errorType BadRequestException and message "No operation matches the provided operation name <operationName>.", where <operationName> is the value copied from the request and the rest is fixed text.
Emulator: answers HTTP 200 with {"errors":[{"message":"A request that names no operation must carry a document with exactly one operation."}]} — wrong status (200 instead of 400), no errorType member, and invented wording.
Why: every HTTP-level client treats 200 as success, so a request AWS rejects is reported as a successful call whose body happens to carry errors; clients that branch on errorType see no classification at all, and retry/report logic keyed on "BadRequestException" never fires.
Fix: the GraphQL data-plane request handler's operation-selection step (document/operationName resolution) and the error serializer that builds the errors[] entry — it must emit the 400 status and the errorType/message pair.

Cause 3 of 5: util.authType() does not exist in the APPSYNC_JS runtime. Failing check: appsync.graphql-util-auth-type-names-each-caller-mode.
AWS: recorded behavior only. On an API whose default mode is API_KEY with AWS_IAM as an additional provider, a resolver importing { util } from '@aws-appsync/utils' and returning util.authType() resolves to the string naming the mode that authorized the request: "API Key Authorization" for a request carrying x-api-key, "IAM Authorization" for a SigV4-signed request. HTTP 200, no errors member.
Emulator: the field resolves to null and the response carries {"errorType":"TypeError","message":"util.authType is not a function","path":["mode"]} — the util object the runtime injects has no authType member at all.
Why: any resolver that branches on the caller's auth mode (the documented way to vary behavior between key and IAM callers in a multi-auth API) fails at runtime instead of resolving, so authorization-dependent fields are unusable against the emulator.
Fix: the APPSYNC_JS runtime's @aws-appsync/utils util binding — add authType(), returning the per-request authorization mode the data-plane handler already determined when it accepted the request.

Cause 4 of 5: util.matches uses JavaScript substring semantics instead of whole-string Java Pattern semantics. Failing check: appsync.js-util-matches-requires-whole-string-match.
AWS: recorded behavior only; util.matches follows java.util.regex Pattern.matches, i.e. the pattern must match the ENTIRE subject and is case-sensitive unless the pattern says otherwise (inline (?i) is honored). For the recorded pairs (pattern, subject) the verdicts are: ("a.c","abc")=true, ("b","abc")=false, ("[0-9]+","2048")=true, ("[0-9]+","20x48")=false, ("Ab","ab")=false, ("(?i)Ab","ab")=true.
Emulator: returns [true, true, true, true, false, true] — it reports true whenever the pattern matches ANY substring, so ("b","abc") and ("[0-9]+","20x48") are wrongly true. Anchoring, not case handling, is what diverges.
Why: util.matches is the standard input-validation primitive in AppSync resolvers; a substring match accepts values the real service rejects, so validation written against AWS silently lets malformed input through the emulator (and test suites that assert a rejection pass wrongly).
Fix: the APPSYNC_JS runtime's util.matches implementation — anchor the pattern over the whole subject (and keep inline-flag support) rather than delegating to a JS search/test.

Cause 5 of 5: util.matches with a malformed pattern raises a resolver error instead of returning undefined. Failing check: appsync.js-util-matches-malformed-pattern-returns-undefined.
AWS: recorded behavior only. util.matches called with a pattern that is not a valid regular expression (recorded: "a[c") returns undefined; the resolver continues, the field resolves normally (the probe renders typeof/value as "undefined:") and the response carries NO errors member — HTTP 200 with data for both the malformed field and its well-formed sibling.
Emulator: the call raises, the field is nulled, and the response adds an error {"errorType":"Code","message":"code.js:8:19: This value is not a regular expression.","path":["malformed"]} — i.e. a raised Code error where AWS has a quiet undefined return.
Why: a resolver that guards on a pattern built at runtime loses the whole field (and its siblings' response shape gains an errors member) where AWS would simply treat the comparison as not-applicable, turning a tolerated condition into a hard field failure.
Fix: the APPSYNC_JS runtime's util.matches implementation — on a pattern that fails to compile, return undefined instead of raising into the resolver's error path.

Traces: the five failing check ids are listed in trace_ids, one per cause as named above.

## Evidence
Cause 1 — appsync.create-function-name-length-bounds:
  expected ('BadRequestException', 'Function Name not specified.')
  got      ('BadRequestException', 'The Function name is invalid. Please refer to the documentation for more details.')
  (the same call with 65536- and 65537-character names matched AWS exactly, so only the empty-name branch diverges)

Cause 2 — appsync.graphql-multi-operation-document-without-operation-name-rejected:
  expected HTTP 400, body {"errors": [{"errorType": "BadRequestException", "message": "Missing operation name."}]}
  got      HTTP 200, body {"errors": [{"message": "A request that names no operation must carry a document with exactly one operation."}]}

Cause 3 — appsync.graphql-util-auth-type-names-each-caller-mode:
  expected HTTP 200, {"data": {"mode": "API Key Authorization"}} for the x-api-key request and {"data": {"mode": "IAM Authorization"}} for the SigV4 request
  got      HTTP 200, {"data": {"mode": null}, "errors": [{"path": ["mode"], "message": "util.authType is not a function", "errorType": "TypeError", "locations": [...]}]}

Cause 4 — appsync.js-util-matches-requires-whole-string-match:
  pairs [['a.c','abc'], ['b','abc'], ['[0-9]+','2048'], ['[0-9]+','20x48'], ['Ab','ab'], ['(?i)Ab','ab']]
  expected [true, false, true, false, false, true]
  got      [true, true,  true, true,  false, true]

Cause 5 — appsync.js-util-matches-malformed-pattern-returns-undefined:
  expected {"data": {"wellFormed": "boolean:true", "malformed": "undefined:"}} with no errors member
  got      {"data": {"wellFormed": "boolean:true", "malformed": null}, "errors": [{"path": ["malformed"], "message": "code.js:8:19: This value is not a regular expression.", "errorType": "Code", "locations": [...]}]}

## Steps to Reproduce
Cause 1: CreateGraphqlApi (authenticationType=API_KEY); CreateDataSource(name="local_source", type="NONE"); call CreateFunction with name="" (disable client-side parameter validation), dataSourceName="local_source", functionVersion="2018-05-29" and both VTL templates. Observe the refusal message; compare with the same call using a 65537-character name.

Cause 2: CreateGraphqlApi (API_KEY) + CreateApiKey; StartSchemaCreation with 'type Query { pick(label: String!): String } schema { query: Query }'; CreateDataSource type=NONE; CreateResolver (APPSYNC_JS) on Query.pick echoing ctx.args.label. POST to uris.GRAPHQL with x-api-key and body {"query": "query First { pick(label: \"one\") }\nquery Second { pick(label: \"two\") }"} and NO operationName. Observe HTTP status and body.

Cause 3: CreateGraphqlApi with authenticationType=API_KEY and additionalAuthenticationProviders=[{authenticationType: AWS_IAM}] + CreateApiKey; schema 'type Query { mode: String @aws_api_key @aws_iam }'; CreateResolver (APPSYNC_JS) on Query.mode whose response() returns util.authType(). POST 'query { mode }' once with x-api-key and once SigV4-signed for service "appsync".

Causes 4 and 5: CreateGraphqlApi (API_KEY) + CreateApiKey; a schema with String fields; CreateResolver (APPSYNC_JS) whose response() calls util.matches(pattern, subject). For cause 4 map the six (pattern, subject) pairs above and return JSON.stringify of the verdicts. For cause 5 use pattern 'a[c' on subject 'abc' in one field and 'a.c' in a sibling field, returning `${typeof verdict}:${verdict}`. POST the query with x-api-key and compare status, data and the presence of an errors member.
