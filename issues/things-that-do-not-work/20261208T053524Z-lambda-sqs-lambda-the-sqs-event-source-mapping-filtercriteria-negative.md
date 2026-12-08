Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.esm-filter-criteria-non-matching-not-invoked
Issue-Key: lambda__sqs.esm-filter-criteria-non-matching-not-invoked|_collect#14|Timeout|resp = sqs.receive_message(
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# lambda: the SQS event-source-mapping FilterCriteria negative scenario never reaches a verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: an SQS event source mapping with FilterCriteria never produces the filtered/unfiltered outcome the recording shows.
AWS: recorded behavior only — in the recording a record that does NOT match the mapping's FilterCriteria is deleted from the queue without invoking the function, while a matching record is delivered and the function writes it to the output queue. Both outcomes are observable inside the budget.
Emulator: 'Check timed out after 60.0s' — the scenario never converges, so neither the non-matching record's silent removal nor the matching record's delivery is observable.
Why: a client cannot tell whether FilterCriteria is applied at all; a filter that is ignored (every record delivered) and a poller that never delivers are both consistent with what the emulator exhibits, and both break consumers that rely on filtering for correctness and cost.
Fix: the event-source-mapping poller for SQS and its FilterCriteria evaluation/delete-without-invoke path. The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: lambda__sqs.esm-filter-criteria-non-matching-not-invoked.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' (SERVICES = lambda, sqs; GROUP event-propagation). The check creates an input queue with VisibilityTimeout 60, a function, an output queue and a mapping with FilterCriteria; no assertion was reached.

## Steps to Reproduce
1. Create an input SQS queue, an output queue and a function that relays records to the output queue.
2. Create an event source mapping on the input queue with FilterCriteria that matches only some message bodies.
3. Send one non-matching and one matching message. The scenario does not complete within 60 s — neither the silent removal of the non-matching record nor the delivery of the matching one is observable.
