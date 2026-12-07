Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest
Issue-Key: codecommit__events__sqs.approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest|run#15|AssertionError|assert _rule_is_live(ctx, events, sqs, url, f"{stem}-liveness"), (
Issue-Commit: 989b2b52162d8e717b7fe1ab3686464b2756b7c8

# codecommit__events__sqs: a PutEvents event from a custom source never reaches the SQS target of a rule whose pattern combines a multi-valued source with a nested detail prefix filter

> _Note: this issue was identified against the code base at commit `989b2b52162d8e717b7fe1ab3686464b2756b7c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause.

Cause 1 of 1: an event published with PutEvents onto the default bus is never delivered to the SQS target of an ENABLED rule whose EventPattern lists two sources and filters on a nested detail member with a content-based prefix matcher, so the rule's liveness can never be shown and the whole CodeCommit approval-rule-template eventing scenario is ungradable. Failing check: codecommit__events__sqs.approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest.

AWS: PutRule accepts an EventPattern (Smithy: PutRule.EventPattern, @length min 0 max 4096; a pattern EventBridge cannot parse is refused with InvalidEventPatternException — the pattern here was ACCEPTED, so EventBridge undertakes to match against it). EventBridge matches an event field-by-field against the pattern: a JSON array value matches when the event's value equals ANY member of the array, so `"source": ["aws.codecommit", "com.example.review-gates"]` matches a custom source exactly as it matches an AWS one; and a content-based filter `{"prefix": "<stem>"}` nested under `detail` matches when the event's detail member is a string starting with that value. Every rule whose pattern matches gets the event dispatched to each of its targets; for an SQS target the message body is the event envelope (source, detail-type, detail, account, region, resources). Smithy: PutEvents.Entries is @length min 1 max 10 and the output's FailedEntryCount defaults to 0 — a FailedEntryCount of 0 means EventBridge accepted every entry for publication, i.e. a non-delivery afterwards is not reported to the caller anywhere.

Emulator: PutRule accepts the pattern and PutTargets accepts the queue (FailedEntryCount 0 on both), the queue policy grants sqs:SendMessage to events.amazonaws.com conditioned on the rule ARN, and PutEvents answers FailedEntryCount 0 for each liveness entry — but ReceiveMessage against the rule's target queue never returns a message whose `source` is the custom source. The check performs 18 rounds of PutEvents followed by ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5) and ends with `AssertionError: no liveness event reached the rule's queue`, so no event with that pattern was ever routed in roughly 90 s of long polling. The event is accepted and then silently dropped: no FailedEntries entry, no dead-letter, no error.

Why: a client that scopes a rule to several sources at once and narrows it with a nested `detail` prefix filter — the normal way to watch one family of CodeCommit resources while keeping a custom liveness/probe source on the same rule — gets no deliveries at all, while every API call it made reported success. Fan-out, probe/canary and audit pipelines built on such a rule appear healthy and deliver nothing, and nothing downstream can distinguish 'no matching event occurred' from 'the match was lost'.

Fix: EventBridge's rule-matching and target-dispatch path for PutEvents — specifically the event-pattern matcher's handling of a content-based `{"prefix": ...}` filter nested inside `detail` and of a multi-valued `source` array that includes a non-`aws.*` source, and the SQS target dispatch that must follow a match. Related open issues cover different matchers and do NOT cover this one: 20261127T115057Z-events-3-causes-the-event-pattern-matcher-drops.md (anything-but / exists / suffix) and 20261130T211353Z-events-sqs-the-empty-string-prefix-suffix-wildcard.md (empty-string prefix/suffix/wildcard on a custom bus); this failure is on the DEFAULT bus with a non-empty prefix nested under detail plus a two-value source list.

Traces: codecommit__events__sqs.approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest (fails at the liveness gate, before any CodeCommit approvalRuleTemplateCreated/Updated assertion is reached).

## Evidence
Expected (AWS): PutRule(EventPattern={"source":["aws.codecommit","com.example.review-gates"],"detail-type":["CodeCommit Approval Rule Template Change"],"detail":{"approvalRuleTemplateName":[{"prefix":"<stem>"}]}}) with an SQS target; PutEvents(Entries=[{Source:"com.example.review-gates", DetailType:"CodeCommit Approval Rule Template Change", Detail:{"approvalRuleTemplateName":"<stem>-liveness"}}]) -> FailedEntryCount 0 and, within a few seconds, a ReceiveMessage on the target queue returns a message whose body has source == "com.example.review-gates", detail-type == "CodeCommit Approval Rule Template Change" and detail.approvalRuleTemplateName == "<stem>-liveness".

Actual (emulator): PutRule, PutTargets, SetQueueAttributes and every PutEvents all succeed (PutEvents FailedEntryCount == 0), but 18 consecutive ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5) calls return no message from the custom source. The check aborts with:
  AssertionError: no liveness event reached the rule's queue
  (check_codecommit__events__sqs_approval_rule_template_create_and_update_reach_a_rule_queue_with_the_template_digest.py line 173)
Fixed text of the failure is the harness's; the requirement it asserts is the delivery itself. Variable parts (<stem>, queue URL, rule name, account, region) come from the request and the emulator's state and are not part of the requirement.

## Steps to Reproduce
1. sqs.create_queue -> QueueUrl; get_queue_attributes(AttributeNames=["QueueArn"]) -> queue_arn.
2. events.put_rule(Name=R, State="ENABLED", EventPattern=json.dumps({"source": ["aws.codecommit", "com.example.review-gates"], "detail-type": ["CodeCommit Approval Rule Template Change"], "detail": {"approvalRuleTemplateName": [{"prefix": STEM}]}})) -> RuleArn.
3. sqs.set_queue_attributes with a Policy allowing events.amazonaws.com sqs:SendMessage on queue_arn conditioned on ArnEquals aws:SourceArn = RuleArn.
4. events.put_targets(Rule=R, Targets=[{"Id": "art-queue", "Arn": queue_arn}]) -> FailedEntryCount 0.
5. events.put_events(Entries=[{"Source": "com.example.review-gates", "DetailType": "CodeCommit Approval Rule Template Change", "Detail": json.dumps({"approvalRuleTemplateName": STEM + "-liveness"})}]) -> FailedEntryCount 0.
6. sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop. Observed: no message with body source == "com.example.review-gates" ever arrives (repeat steps 5-6 18 times to confirm). Expected: the envelope is delivered.
