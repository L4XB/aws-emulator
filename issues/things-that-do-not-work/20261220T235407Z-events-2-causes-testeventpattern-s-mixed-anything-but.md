Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.test-event-pattern-anything-but-mixed-string-number-list-rejected events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.test-event-pattern-anything-but-mixed-string-number-list-rejected|run#7|AssertionError|assert message == expected, (
Issue-Key: events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# events: 2 causes — TestEventPattern's mixed anything-but refusal message is mis-positioned and duplicated, and unsupported anything-but operands are accepted instead of refused

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestEventPattern

## Description
Two independent defects in the EventBridge event-pattern validator's handling of the `anything-but` operator, both reached through TestEventPattern. (The open issue 20261127T115057Z-events-3-causes-the-event-pattern-matcher-drops.md covers the MATCHER's verdicts for anything-but/exists/suffix on well-formed patterns; neither cause below is a matching verdict — they are the VALIDATOR's refusal of malformed anything-but operands — so that issue does not cover them.)

Cause 1 of 2: the InvalidEventPatternException message for a mixed string/number `anything-but` list carries its parse-position clause twice and at the wrong column.
AWS: Smithy — TestEventPattern(EventPattern @required @length(0,4096), Event @required) -> Result:Boolean, error InvalidEventPatternException (client, HTTP 400). The refusal message for an `anything-but` list whose elements are not all numbers or all strings is one line of fixed text followed by exactly ONE parse-position clause: fixed text `Event pattern is not valid. Reason: Inside anything but list, either all values are number or string, mixed type is not supported`, then a newline and ` at [Source: (String)"<the EventPattern body exactly as sent>"; line: 1, column: <column>]`. The variable parts are the echoed pattern body (verbatim from the request) and the 1-based column, which is the column just PAST the token the parser stopped on (one more than the column of that token's last character); `line` is 1 for a single-line body.
Emulator: returns InvalidEventPatternException (code correct) but with the position clause APPENDED TWICE — `...mixed type is not supported\n at [Source: (String)"<body>"; line: 1, column: 58]\n at [Source: (String)"<body>"; line: 1, column: 58]` — and with the column one too small (it reports the column OF the stopping token's last character rather than the column just past it; for the recorded pattern it answered 58 where AWS answers 59; 58/59 are that one pattern's values, the requirement is the +1 rule, not the literal number).
Why: a client or SDK test that matches the refusal sentence, or any tool that parses the `[Source: ...; line: N, column: N]` clause to point a user at the offending character in their pattern, is handed a doubled clause and a position one character short of the real one.
Fix: the event-pattern validator's error-message formatter for anything-but type mixing (the parse-position suffix builder) — it must emit the clause once and use the past-the-token column.
Traces: events.test-event-pattern-anything-but-mixed-string-number-list-rejected.

Cause 2 of 2: `anything-but` operands that AWS refuses as invalid patterns are ACCEPTED and merely evaluated.
AWS: recorded behavior only (the operand grammar is prose in https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-create-pattern-operators.html, not in the Smithy model); the model supplies only the error shape InvalidEventPatternException (client, HTTP 400). AWS refuses each of these `anything-but` operands with HTTP 400 / `InvalidEventPatternException` and the message `Event pattern is not valid. Reason: <reason>` followed by the ` at [Source: (String)"<pattern body>"; line: 1, column: <column>]` clause (the column being just past the token the parser stopped on), where `<reason>` is the fixed text for the operand class: a scalar `null` or `true` -> `Value of anything-but must be an array or single string/number value.`; an empty list `[]` -> `Inside anything but list, either all values are number or string, mixed type is not supported`; a list holding null or boolean (`[null]`, `[true]`) -> `Inside anything but list, start|null|boolean is not supported.` with the position clause repeated twice; an empty object `{}` -> `Anything-But expression name not found`; a nested matcher AWS does not allow under anything-but (`{"numeric": [...]}`, `{"exists": true}`, `{"cidr": "..."}`) -> `Unsupported anything-but pattern: <matcher name>`; `{"suffix": ""}` -> `Null prefix/suffix not allowed`.
Emulator: accepts such a pattern — it answers HTTP 200 with `{"Result": false}` instead of refusing with InvalidEventPatternException, so the malformed operand is silently treated as a non-matching matcher.
Why: PutRule/PutEvents share this validator, so a rule written with one of these malformed operands is accepted at creation and then silently never matches anything; the author gets no refusal at the point of the mistake and only discovers it as missing deliveries.
Fix: the event-pattern validator's anything-but operand parsing (operand type check and nested-matcher whitelist) in the shared pattern-compilation component, plus the same refusal message/position formatter as cause 1.
Traces: events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected.

## Evidence
Cause 1 — expected (exactly one position clause, column just past the stopping token):
`Event pattern is not valid. Reason: Inside anything but list, either all values are number or string, mixed type is not supported\n at [Source: (String)"{"detail": {"state": [{"anything-but": ["initializing", 1]}]}}"; line: 1, column: 59]`
got (clause duplicated, column one short):
`...mixed type is not supported\n at [Source: (String)"{"detail": {"state": [{"anything-but": ["initializing", 1]}]}}"; line: 1, column: 58]\n at [Source: (String)"{...}"; line: 1, column: 58]`
Fixed text = everything up to `mixed type is not supported` and the ` at [Source: (String)"..."; line: N, column: N]` skeleton; variable = the echoed pattern body (from the request) and the column (derived from where parsing stopped).

Cause 2 — expected HTTP 400 `InvalidEventPatternException` with the per-operand reason listed above; got HTTP 200 `{'Result': False}` (ResponseMetadata HTTPStatusCode 200, content-type application/x-amz-json-1.1). The check's refusal helper reports: `the call was expected to be refused but returned {'Result': False, ...}`.

## Steps to Reproduce
1. Call TestEventPattern with EventPattern `{"detail": {"state": [{"anything-but": ["initializing", 1]}]}}` and any well-formed event envelope. Read the InvalidEventPatternException message: the ` at [Source: ...]` clause appears twice and its column is one less than AWS's — cause 1.
2. Call TestEventPattern with each of these EventPatterns (same envelope), where M is the anything-but operand: `{"detail": {"state": [{"anything-but": M}]}}` for M in `null`, `true`, `[]`, `[null]`, `[true]`, `{}`, `{"numeric": [">", 1]}`, `{"exists": true}`, `{"cidr": "10.0.0.0/8"}`, `{"suffix": ""}`. Each must be refused with HTTP 400 InvalidEventPatternException and the operand's reason sentence; the emulator answers HTTP 200 `{"Result": false}` — cause 2.
3. For contrast, the legal neighbour of each (e.g. `{"anything-but": "null"}`, `{"exists": true}`, `{"cidr": "10.0.0.0/8"}` used directly as the matcher) must still evaluate normally.
