Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-attribute-value-separators-count-twice-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-attribute-value-separators-count-twice-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the lookup to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: de2ca7cac0a5f29aff72e5da8ce85076e9f1079b

# cloudtrail LookupEvents never enforces the LookupAttribute AttributeValue 2000-character limit (separators counting double), so oversize values are accepted with 200

> _Note: this issue was identified against the code base at commit `de2ca7cac0a5f29aff72e5da8ce85076e9f1079b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: `LookupEvents` accepts a `LookupAttributes[].AttributeValue` of any length, so the modeled length constraint — and AWS's rule that four separator characters weigh two each against it — is never applied.

AWS: Smithy model (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json) — `LookupAttribute.AttributeValue` is `@required` with `@length(min: 1, max: 2000)`, and its documentation states: "The maximum length for the AttributeValue is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards the 2000 character limit." A value whose weighted length exceeds the limit is refused with the modeled client error `InvalidLookupAttributesException` (httpError 400, awsQueryError code `InvalidLookupAttributes`). Recorded behavior shows the refusal message is one of two fixed sentences:
  * plain overflow (no separator characters involved): `The maximum attribute value length is <limit> characters.`
  * overflow reached through the doubling rule: `The maximum attribute value length is <limit> characters. The following characters ('_', ' ', ',', '\n') count as two characters towards this limit.`
The fixed text is everything but `<limit>`; `<limit>` is the service's modeled maximum (2000 per the model above), i.e. the only variable part, and it is taken from the service's constraint and not from any one request. Which of the two sentences is used is itself part of the contract: the second is returned exactly when the request only overflows because one or more of `_`, space, `,` or newline were counted twice.

Emulator: every value is accepted. The check binary-searches the accepted/refused boundary between 1 and 4096 raw characters and finds no boundary — i.e. no length is ever refused — and then the first value that must be refused (a plain value one character past the discovered limit) comes back `HTTP 200` with `{'Events': []}`: `AssertionError: expected the lookup to be refused, but it succeeded: {'Events': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`. Values built purely from separator characters (half the limit plus one underscore, space, newline or comma) are likewise accepted, so the doubling rule is not implemented either.

Why: a client that relies on CloudTrail rejecting an over-long lookup filter sees it silently succeed against the emulator and return an empty page, so code paths that catch `InvalidLookupAttributesException` to trim or re-chunk the filter are never exercised; the same request against real AWS is a 400. Because the emulator answers `Events: []` instead of refusing, a caller cannot distinguish "nothing matched" from "your filter was rejected", which inverts the meaning of an empty result.

Fix: the input validation for `LookupEvents` — the `LookupAttributes` member check that runs before the log is read, in the operation's handler/validation (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs, handler documented from line 1; no weighted-length check is applied there today). It must compute the weighted length of each `AttributeValue` (every character counts 1, except `_`, ` `, `,` and `\n` which count 2), compare it to the modeled maximum, and on overflow return `InvalidLookupAttributesException` with HTTP 400 and the appropriate one of the two sentences above, choosing the doubling sentence exactly when the request fits the limit in raw characters but not in weighted characters.

Traces: cloudtrail.lookup-attribute-value-separators-count-twice-rejected.

## Evidence
Expected (AWS): LookupEvents with LookupAttributes=[{AttributeKey: EventName, AttributeValue: <2001 plain characters>}] -> HTTP 400, Error.Code `InvalidLookupAttributesException`, Error.Message `The maximum attribute value length is 2000 characters.`; with AttributeValue = 1001 underscores (or 1001 spaces, or 1999 plain characters plus one newline, or 1999 plain characters plus one comma) -> HTTP 400, same code, Error.Message `The maximum attribute value length is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards this limit.` Values at or under the weighted limit -> HTTP 200 with `Events: []`.

Actual (emulator): no value is ever refused. The boundary search over 1..4096 raw characters finds every length accepted, and the first mandated refusal returns HTTP 200: `{'Events': [], 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '13', ...}}}`. Harness failure: `check_cloudtrail_lookup_attribute_value_separators_count_twice_rejected.py` line 88 -> `_refusal` line 33 -> `AssertionError: expected the lookup to be refused, but it succeeded`.

## Steps to Reproduce
1. Boot the emulator and point a botocore `cloudtrail` client at it.
2. Call `lookup_events(LookupAttributes=[{'AttributeKey': 'EventName', 'AttributeValue': 'q' * 2001}], MaxResults=1)` — expect `ClientError` with code `InvalidLookupAttributesException` and message `The maximum attribute value length is 2000 characters.`; the emulator answers HTTP 200 with `Events: []`.
3. Call `lookup_events(LookupAttributes=[{'AttributeKey': 'EventName', 'AttributeValue': '_' * 1001}], MaxResults=1)` (also with `' ' * 1001`, with `'q' * 1999 + '\n'`, and with `'q' * 1999 + ','`) — expect the same error code with the doubling sentence appended; the emulator answers HTTP 200.
4. Confirm the boundary: no `AttributeValue` length up to 4096 raw characters is refused.
5. Replay check `cloudtrail.lookup-attribute-value-separators-count-twice-rejected`.
