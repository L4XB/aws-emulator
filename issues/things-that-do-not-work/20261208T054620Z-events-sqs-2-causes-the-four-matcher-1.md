Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent events__sqs.deleted-rule-stops-delivering-while-a-sibling-rule-on-the-same-pattern-keeps-delivering
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|observed = {rule: [i for f in fs for i in f.result()] for rule, fs in futures.items()}
Issue-Key: events__sqs.deleted-rule-stops-delivering-while-a-sibling-rule-on-the-same-pattern-keeps-delivering|run#35|TimeoutError|raise TimeoutError(
Issue-Commit: 3bdc3bf3c81754c127ff8f2c74d1431fbd1ee7b5

# events__sqs: 2 causes — the four-matcher 1,000-event custom-bus fanout and the post-DeleteRule quiet window both reach no verdict inside the run budget

> _Note: this issue was identified against the code base at commit `3bdc3bf3c81754c127ff8f2c74d1431fbd1ee7b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Two surviving root causes under the service heading events__sqs. Both are custom-bus PutEvents→rule→SQS-target delivery scenarios that the emulator never lets converge, so neither of their delivery contracts is ever observable. Neither failing check was marked ALREADY FILED or OWNED by the replay report.

Related open issues that do NOT carry these checks' replay keys and therefore do not cover them: 20261204T053205Z-events-sqs-the-1-000-event-custom-bus--r2.md and 20261206T152830Z-events-sqs-the-1-000-event-custom-bus-1257a9.md describe the same fanout scenario as Cause 1 (a fixer closing this issue should re-replay the check ids below rather than assume those cover it); 20261206T102929Z-events-sqs-2-causes-a-rule-target-that.md and 20261130T211353Z-events-sqs-the-empty-string-prefix-suffix-wildcard.md are adjacent custom-bus delivery issues but name neither check.

Cause 1 of 2: a custom bus carrying four rules, each using a different matcher kind over the same event shape, never reaches an observable fanout verdict.
AWS: the wire surface is modeled (Smithy eventbridge: CreateEventBus; PutRule.EventPattern @length 0..4096 with RuleName @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$; PutTargets; PutEvents.Entries @length min 1 max 10, output FailedEntryCount default 0 plus one Entries[].EventId per accepted entry). The delivery semantics are recorded/documented behavior only: PutEvents accepts at most 10 entries per call and answers FailedEntryCount 0 with a non-empty EventId per accepted entry; delivery to a rule's target is at-least-once with NO ordering guarantee; and a rule receives exactly the events its EventPattern selects. Over one workload on one bus, a prefix matcher on a detail string, a numeric-range matcher on a detail number, a detail-type matcher and an anything-but matcher on that same detail string must each receive every event its own predicate selects (duplicates legal, drops not), no event its predicate rejects, and the prefix and anything-but rules on the same field value must partition the space exactly — disjoint supports whose union equals the match-everything rule's support.
Emulator: the check is killed at the harness cap (`Error: Check timed out after 60.0s`) with none of its at-least-once, no-foreign-event, partition or order-independence assertions reached. The check's own internal budgets are 240 s for the four-queue warm-up and 120 s per queue to drain to two consecutive empty ReceiveMessage calls, so the cutoff means the warm-up/drain stage never converged: the warm-up publishes throwaway events for two field values (one inside and one outside the prefix/anything-but split, which between them must reach all four rules) and requires each of the four queues to prove it received at least one message. Hypothesis (the replay output reports only the cutoff, not which poll blocked): at least one of the four rules — most plausibly the anything-but or numeric-range matcher, the two matchers this check uniquely exercises on a custom bus — never delivers, so that observable condition never becomes true.
Why: a client fanning one bus out to several consumers with different matchers cannot establish that each consumer sees exactly its own slice. A matcher that silently selects nothing switches a consumer off with no error at all — PutEvents still answers FailedEntryCount 0 with EventIds — so a topology that drops a whole class of events, or a complementary rule pair that stops partitioning and double-delivers, ships undetected.
Fix: the EventBridge rule-matching and target-dispatch path for a custom bus — the pattern matchers (prefix on a detail string, numeric range on a detail number, detail-type, anything-but) and the per-rule dispatch to an SQS target when one bus holds several rules.
Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

Cause 2 of 2: after a rule is deleted, the check that no further event reaches its former queue while a sibling rule on the identical pattern keeps delivering never reaches a verdict — the post-delete quiet window never completes inside the run budget.
AWS: modeled surface (Smithy eventbridge: DeleteRule.Name required, Force default false, errors ConcurrentModificationException/ManagedRuleException/ResourceNotFoundException (client, HTTP 400); DescribeRule and ListRules both error ResourceNotFoundException (client, HTTP 400)). Recorded behavior for the rest: once RemoveTargets then DeleteRule have succeeded, DescribeRule on that rule is refused with HTTP 400, error code `ResourceNotFoundException` and message `Rule <rule> does not exist on EventBus <bus>.` — the fixed text is `Rule `, ` does not exist on EventBus ` and the trailing `.`, with the rule name and the bus name taken verbatim from the request; ListRules on the bus then lists only the surviving rule; and routing stops converging on the deleted rule, so after a bounded settling period every freshly published event reaches the surviving rule's queue and none reaches the deleted rule's queue.
Emulator: the check raises `TimeoutError: no 30 s window passed in which the deleted rule's queue received none of the fresh events: the run budget ended first; not graded` (verdict [error]). The stages before it did pass — the positive control saw both rules deliver the same event, and the DescribeRule refusal and ListRules assertions were not the failure — so the unobserved part is exactly whether DeleteRule stops routing. Hypothesis (the raised path reports budget exhaustion, not the leak list): either an event still reaches the deleted rule's queue and restarts the quiet window each time, or the publish→SQS delivery latency on this bus is too high for the 30 s quiet window plus 10 s hold to close inside the run budget. Either way the emulator never demonstrates that a deleted rule stops delivering.
Why: a client that removes a consumer by deleting its rule has no way, against this emulator, to confirm the consumer is actually detached — a rule that keeps routing after DeleteRule keeps writing to a queue the operator believes is disconnected (and would keep paying/processing), while the control-plane views (DescribeRule, ListRules) report it gone.
Fix: the DeleteRule handler and the state it mutates — the rule index the PutEvents routing path reads must drop the rule (and its targets) when DeleteRule returns, so the dispatch path stops selecting it; and the custom-bus dispatch latency that makes the quiet window observable.
Traces: events__sqs.deleted-rule-stops-delivering-while-a-sibling-rule-on-the-same-pattern-keeps-delivering.

## Evidence
Cause 1 — replay verdict: [mismatch] events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent — `Error: Check timed out after 60.0s`. No assertion in the check body was reached.
Expected (AWS), in order, on one custom bus with four rules (r1 prefix on detail.tenant, r2 numeric range on detail.n, r3 detail-type match-everything, r4 anything-but on detail.tenant), each with its own SQS target:
  1. a warm-up publish for two tenant values causes all four queues to receive at least one message, after which each drains to two consecutive empty receives;
  2. 1,000 events published in PutEvents batches of 10, every batch answering FailedEntryCount 0, len(Entries) == len(batch), and a non-empty EventId per entry;
  3. per rule: nothing expected is missing, nothing its pattern rejects is present, total received >= number expected (at-least-once permits more, never fewer);
  4. r3's support covers every published event; r1's and r4's supports are disjoint and their union equals r3's support.
Actual (emulator): terminated at the 60 s cap with none of 1-4 observed, although the check's own budgets for stage 1 are 240 s (warm-up) and 120 s per queue (drain-to-empty) — i.e. stage 1 did not converge.

Cause 2 — replay verdict: [error] events__sqs.deleted-rule-stops-delivering-while-a-sibling-rule-on-the-same-pattern-keeps-delivering:
```
File "check_events__sqs_deleted_rule_stops_delivering_while_a_sibling_rule_on_the_same_pattern_keeps_delivering.py", line 233, in run
raise TimeoutError(
TimeoutError: no 30 s window passed in which the deleted rule's queue received none of the fresh events: the run budget ended first; not graded
```
Expected (AWS): after RemoveTargets + DeleteRule on the doomed rule, (a) DescribeRule is refused with HTTP 400 / `ResourceNotFoundException` / `Rule <rule> does not exist on EventBus <bus>.` (fixed text as quoted; `<rule>` and `<bus>` are the request's rule and bus names), (b) ListRules on the bus holds only the surviving rule, and (c) over a 30 s window with a 10 s hold, every event published reaches the surviving rule's queue and none reaches the deleted rule's queue.
Actual (emulator): (a) and (b) were reached without failing; (c) never closed — the window either kept restarting or delivery was too slow — so the emulator never shows a deleted rule ceasing to deliver. The positive control before the delete did observe both rules delivering the same event, so the bus does deliver.

## Steps to Reproduce
Cause 1:
1. events.CreateEventBus(Name=<bus>).
2. Create four SQS queues; on each set Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on its ARN, conditioned on the bus's rule ARN prefix.
3. events.PutRule on <bus> four times over the event shape {"detail":{"tenant":...,"n":...,"id":...}}: r1 {"source":[S],"detail":{"tenant":[{"prefix":"t-000"}]}}, r2 {"source":[S],"detail":{"n":[{"numeric":[">=",500]}]}}, r3 {"source":[S],"detail-type":[DT]}, r4 {"source":[S],"detail":{"tenant":[{"anything-but":["t-000"]}]}}; events.PutTargets each to its own queue and assert FailedEntryCount 0.
4. PutEvents two throwaway entries (tenant "t-000" and "t-001") on <bus>, then ReceiveMessage on all four queues: observe that at least one queue never receives anything (expected all four, since r1 and r4 are complementary and the two tenants together reach every rule). This is where the run blocks.
5. Then publish 1,000 events in PutEvents batches of 10 and drain all four queues: expect per rule no missing and no foreign ids, total >= expected, and r1/r4 disjoint with union equal to r3's support.

Cause 2:
1. events.CreateEventBus(Name=<bus>).
2. Twice (labels "doomed" and "kept"): events.PutRule(Name=<rule>, EventBusName=<bus>, EventPattern={"source":[S],"detail-type":[DT]}), create an SQS queue, set its Policy allowing events.amazonaws.com sqs:SendMessage conditioned ArnEquals on that rule's ARN, events.PutTargets(Rule=<rule>, Targets=[{Id:"queue", Arn:<queue arn>}]) and assert FailedEntryCount 0.
3. PutEvents a marked entry on <bus> until both queues receive the same marker (positive control).
4. events.RemoveTargets(Rule=<doomed>, Ids=["queue"]) then events.DeleteRule(Name=<doomed>, EventBusName=<bus>).
5. events.DescribeRule(Name=<doomed>, EventBusName=<bus>): expect HTTP 400 `ResourceNotFoundException` `Rule <doomed> does not exist on EventBus <bus>.`; events.ListRules(EventBusName=<bus>, NamePrefix=...): expect only <kept>.
6. PutEvents a fresh marker every 5 s and poll both queues: expect every marker in a 30 s window (watched a further 10 s) to reach <kept>'s queue and NONE to reach <doomed>'s queue. Observe that this window never closes.
