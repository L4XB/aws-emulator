Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.event-subscription-create-rejects-category-outside-source-type dms.event-subscription-stores-every-category-listed-for-its-source-type dms.modify-event-subscription-rejects-a-category-of-the-other-source-type
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: database-migration-service|DescribeEventCategories|NotImplemented
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Implement dms DescribeEventCategories: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEventCategories

## Description
`DescribeEventCategories` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/describe_event_categories.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `DescribeEventCategories` call, so each one unblocks only when `DescribeEventCategories` works: `dms.event-subscription-create-rejects-category-outside-source-type`, `dms.event-subscription-stores-every-category-listed-for-its-source-type`, `dms.modify-event-subscription-rejects-a-category-of-the-other-source-type`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/describe_event_categories.rs`. Replaying the corpus, the emulator refused the `DescribeEventCategories` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DescribeEventCategories operation: operation DescribeEventCategories is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the dms emulator
Call DescribeEventCategories and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
