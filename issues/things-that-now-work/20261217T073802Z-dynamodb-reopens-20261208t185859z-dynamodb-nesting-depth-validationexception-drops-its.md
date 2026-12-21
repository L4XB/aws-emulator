Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.execute-statement-insert-parameter-nesting-depth-32-levels-accepted-33-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.execute-statement-insert-parameter-nesting-depth-32-levels-accepted-33-rejected|run#15|AssertionError|assert message == "Nesting Levels have exceeded supported limits", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# REOPENS 20261208T185859Z-dynamodb-nesting-depth-validationexception-drops-its-detail-clause.md: the ExecuteStatement nesting-depth refusal now carries a detail clause AWS does not send

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
REOPENS 20261208T185859Z-dynamodb-nesting-depth-validationexception-drops-its-detail-clause.md: its fix left the call refused. That issue was resolved by adding the ': Attributes in the item have nested levels beyond supported limit' clause to the nesting-depth refusal; on the PartiQL ExecuteStatement surface AWS sends no such clause, so the call is still refused with text that does not match AWS. THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: the PartiQL INSERT nesting-depth refusal appends a detail clause.
Failing check ids: dynamodb.execute-statement-insert-parameter-nesting-depth-32-levels-accepted-33-rejected.
AWS: recorded behavior only: an ExecuteStatement INSERT whose parameter nests 33 levels (32 are accepted) is refused ValidationException with exactly "Nesting Levels have exceeded supported limits" — the whole message is fixed text — and the row is not stored.
Emulator: it answers "Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit".
Why: a client matching AWS's refusal text for the depth limit on the PartiQL surface does not match; the open issue 20261208T205939Z-dynamodb-nesting-depth-validationexception-drops-its-attributes-in.md asserts the opposite for the write surfaces, so the clause must be decided per surface rather than appended globally.
Fix: the nesting-depth validation message for the PartiQL ExecuteStatement path.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb: 1737/1824 (95%), 87 failed. AssertionError: expected AWS's exact ValidationException message 'Nesting Levels have exceeded supported limits', got 'Nesting Levels have exceeded supported limits: Attributes in the item have nested levels beyond supported limit'. The 32-level parameter is accepted as AWS does.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a table and call ExecuteStatement with an INSERT whose parameter nests 33 levels.
3. Read the ValidationException message; expected the bare 'Nesting Levels have exceeded supported limits'.
4. Or replay the check id in trace_ids.
