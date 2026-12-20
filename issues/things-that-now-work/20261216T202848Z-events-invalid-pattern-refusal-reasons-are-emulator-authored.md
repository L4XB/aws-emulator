Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.prefix-operand-that-is-not-a-string-rejected-and-no-rule-created events.suffix-operand-that-is-not-a-string-rejected-and-no-rule-created events.put-rule-anything-but-suffix-or-wildcard-number-operand-rejected-and-no-rule-stored events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected events.batch-and-redshift-target-parameter-violations-rejected-and-store-no-target events.role-backed-targets-without-role-arn-rejected-and-rule-keeps-no-target events.anything-but-suffix-admits-numbers-null-and-booleans-but-not-empty-arrays-objects-or-absence events.test-event-pattern-cidr-mask-past-address-width-rejected-beside-zero-and-one-bit-masks
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.prefix-operand-that-is-not-a-string-rejected-and-no-rule-created|run#5|AssertionError|assert got == ("InvalidEventPatternException", text), (
Issue-Key: events.suffix-operand-that-is-not-a-string-rejected-and-no-rule-created|run#5|AssertionError|assert (code, msg) == ("InvalidEventPatternException", expected), (
Issue-Key: events.put-rule-anything-but-suffix-or-wildcard-number-operand-rejected-and-no-rule-stored|run#6|AssertionError|assert head == f"Event pattern is not valid. Reason: {reason}", (
Issue-Key: events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected|run#7|AssertionError|assert got == expected, f"anything-but {operand!r} answered {got!r}, expected {expected!r}"
Issue-Key: events.batch-and-redshift-target-parameter-violations-rejected-and-store-no-target|_refusal#26|AssertionError|raise AssertionError(f"PutTargets was expected to be refused but returned {result!r}")
Issue-Key: events.role-backed-targets-without-role-arn-rejected-and-rule-keeps-no-target|_refused#22|AssertionError|raise AssertionError(f"PutTargets without RoleArn was expected to be refused, got {result!r}")
Issue-Key: events.anything-but-suffix-admits-numbers-null-and-booleans-but-not-empty-arrays-objects-or-absence|run#5|AssertionError|assert got is want, (
Issue-Key: events.test-event-pattern-cidr-mask-past-address-width-rejected-beside-zero-and-one-bit-masks|run#8|AssertionError|assert not unmatched, f"(/0 mask, address) pairs that did not match: {unmatched!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events: invalid-pattern refusal reasons are emulator-authored, PutTargets validates no target parameters, and two matcher operators give the wrong verdict (4 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 4: InvalidEventPatternException 'Reason:' clauses for bad operands are the emulator's own sentences.
AWS: PutRule and TestEventPattern model InvalidEventPatternException (client error, HTTP 400); the message's fixed shape is 'Event pattern is not valid. Reason: <reason>\n at [Source: (String)"<the pattern as sent>"; line: 1, column: <column>]' where the pattern text and the column come from the request. The recorded reasons are: 'Prefix expression name not found' for a non-string prefix operand (column 37 for the recorded pattern), 'Suffix expression name not found' for a non-string suffix operand (column 39), 'Unsupported anything-but pattern: wildcard' for anything-but with a wildcard whose operand is not a string, and 'Value of anything-but must be an array or single string/number value.' for anything-but given null/boolean/empty operands.
Emulator: answers 'prefix match pattern must be a string' (column 36), 'suffix match pattern must be a string' (column 38), 'wildcard match pattern must be a string', and 'anything-but match pattern must be a value, a list of values, or one nested string operator' — different fixed text, and the reported column is off by one for prefix and suffix.
Why: a client that keys on the reason text (or on the column it points at) to tell the author which operand is wrong gets a sentence AWS never emits and a column that points one character early.
Failing checks: events.prefix-operand-that-is-not-a-string-rejected-and-no-rule-created, events.suffix-operand-that-is-not-a-string-rejected-and-no-rule-created, events.put-rule-anything-but-suffix-or-wildcard-number-operand-rejected-and-no-rule-stored, events.test-event-pattern-anything-but-null-boolean-empty-and-unsupported-operands-rejected

Cause 2 of 4: PutTargets accepts targets AWS refuses — it validates neither target parameters nor the required RoleArn.
AWS: PutTargets models no ValidationException in its errors list, but the recordings show AWS refusing these with ValidationException at HTTP 400 and storing nothing (ListTargetsByRule does not list the refused target): BatchParameters.ArrayProperties.Size = 1 -> 'Parameter ArrayProperties is not valid. Reason: Size must be in between 2 and 10000.'; RetryStrategy.Attempts = 11 -> 'Parameter RetryStrategy is not valid. Reason: Attempts must be in between 1 and 10.'; RedshiftDataParameters with both Sql and Sqls -> 'Parameter(s) not valid for target <target id>. Reason: Either RedshiftDataParameters.sql or RedshiftDataParameters.sqls need to be provided, but not both'; both DbUser and SecretManagerArn -> 'Parameter(s) not valid for target <target id>. Reason: Either RedshiftDataParameters.dBUser or RedshiftDataParameters.secretsManagerArn could be provided, but not both'; and a role-backed target (Firehose stream, Batch job queue, Redshift cluster, SageMaker pipeline, Run Command document) sent with no RoleArn -> 'RoleArn is required for target ' + the target's Arn + '.' In each the fixed text is as quoted and the variable parts are the target id / target ARN from the request.
Emulator: every one of these PutTargets calls returns 200 with FailedEntryCount 0 and stores the target.
Why: a misconfigured target is accepted and silently never delivers (or delivers unauthenticated), instead of being refused at configuration time with the parameter named — the failure moves from deploy time to run time.
Failing checks: events.batch-and-redshift-target-parameter-violations-rejected-and-store-no-target, events.role-backed-targets-without-role-arn-rejected-and-rule-keeps-no-target

Cause 3 of 4: anything-but with a nested suffix matches values whose type the operator cannot apply to.
AWS: recorded behavior only (operator semantics). {'anything-but': {'suffix': '.tmp'}} admits numbers, null and booleans but NOT an empty array, an object, or an absent field; for the event {'size': {'name': 'x.txt'}} — i.e. the matched leaf is an object — TestEventPattern answers false.
Emulator: answers true for the object case, so anything-but/suffix matches structural values AWS withholds.
Why: a rule written as a negative filter delivers events AWS would never deliver, and TestEventPattern disagrees with the delivery it is supposed to predict.
Failing check: events.anything-but-suffix-admits-numbers-null-and-booleans-but-not-empty-arrays-objects-or-absence

Cause 4 of 4: a /0 CIDR does not match an address of the other family.
AWS: recorded behavior only. A zero-bit mask matches every address the matcher is given regardless of family — '0.0.0.0/0' matches '2001:db8::9' and '::/0' matches '192.0.2.10' — while masks past the address width are refused.
Emulator: both of those pairs answer false.
Why: a catch-all CIDR filter silently drops traffic of the other address family, so a rule meant to match everything matches only half.
Failing check: events.test-event-pattern-cidr-mask-past-address-width-rejected-beside-zero-and-one-bit-masks

Fix: cause 1 in the event-pattern validator's InvalidEventPatternException reason/column rendering; cause 2 in the PutTargets handler's target validation (BatchParameters/RedshiftDataParameters ranges and exclusivity, and the RoleArn requirement for role-backed target types); causes 3 and 4 in the pattern matcher's anything-but/suffix type gate and its cidr operator.

Related open issues, which do NOT carry these checks' replay keys: 20261127T115057Z-events-3-causes-the-event-pattern-matcher-drops.md and 20261127T115057Z-events-5-causes-putevents-accepts-an-over-deep.md.

Traces: the eight failing checks named above.

## Evidence
Cause 1 — e.g. Expected InvalidEventPatternException 'Event pattern is not valid. Reason: Prefix expression name not found\n at [Source: (String)"{"detail": {"region": [{"prefix": {}}]}}"; line: 1, column: 37]'; Actual '... Reason: prefix match pattern must be a string ... column: 36]'. Same shape for suffix (expected 'Suffix expression name not found', column 39; got 'suffix match pattern must be a string', column 38), for anything-but+wildcard (expected reason 'Unsupported anything-but pattern: wildcard'; got 'wildcard match pattern must be a string') and for anything-but null (expected 'Value of anything-but must be an array or single string/number value.'; got 'anything-but match pattern must be a value, a list of values, or one nested string operator').
Cause 2 — Expected ('ValidationException', '<message above>', 400) and the target not stored. Actual: PutTargets returned {'FailedEntryCount': 0, 'FailedEntries': []} with HTTP 200 for every violating target, including every role-backed target sent without RoleArn.
Cause 3 — Expected TestEventPattern of {'anything-but': {'suffix': '.tmp'}} on {'size': {'name': 'x.txt'}} == False. Actual: True.
Cause 4 — Expected ('0.0.0.0/0','2001:db8::9') and ('::/0','192.0.2.10') to match. Actual: both answered false.

## Steps to Reproduce
Cause 1: PutRule/TestEventPattern with {"detail": {"region": [{"prefix": {}}]}}, {"detail": {"fileName": [{"suffix": {}}]}}, {"detail": {"file": [{"anything-but": {"wildcard": 5}}]}} and {"detail": {"state": [{"anything-but": null}]}} and compare code/message/column.
Cause 2: PutRule a DISABLED rule, then PutTargets with BatchParameters.ArrayProperties.Size=1, RetryStrategy.Attempts=11, RedshiftDataParameters with both Sql and Sqls, with both DbUser and SecretManagerArn, and each role-backed target ARN without RoleArn; check for a refusal and ListTargetsByRule.
Cause 3: TestEventPattern {'detail': {'size': [{'anything-but': {'suffix': '.tmp'}}]}} against an event whose detail.size is an object.
Cause 4: TestEventPattern a cidr '0.0.0.0/0' pattern against an IPv6 address and '::/0' against an IPv4 address.
