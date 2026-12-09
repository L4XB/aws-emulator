Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot__sqs.rule-sqs-action-with-a-role-iot-cannot-assume-is-rejected-and-never-delivers iot__sqs.sqs-action-role-not-trusting-iot-rejected-while-its-trusted-twin-delivers iot__sqs.sqs-action-naming-a-fifo-queue-rejected-while-a-standard-queue-rule-delivers
Issue-Key: iot__sqs.rule-sqs-action-with-a-role-iot-cannot-assume-is-rejected-and-never-delivers|_error#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iot__sqs.sqs-action-role-not-trusting-iot-rejected-while-its-trusted-twin-delivers|_refused#16|AssertionError|raise AssertionError(f"expected CreateTopicRule to be refused, it returned {out!r}")
Issue-Key: iot__sqs.sqs-action-naming-a-fifo-queue-rejected-while-a-standard-queue-rule-delivers|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Commit: 110a777fe110ca4b9c7fdc45c7a23461ec9d9b26

# iot__sqs: 2 net-new causes — CreateTopicRule accepts an sqs action whose role IoT cannot assume, and accepts an sqs action naming a FIFO queue, instead of refusing both with InvalidRequestException

> _Note: this issue was identified against the code base at commit `110a777fe110ca4b9c7fdc45c7a23461ec9d9b26`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
THIS BUNDLE CONTAINS 2 CAUSES.

Two independent create-time validations missing from IoT's `sqs` topic-rule action. They share the service token `iot__sqs` (the suite heading all three failing checks are listed under) and are bundled only for that reason — each must be closed on its own.

Related open issue: `20261209T085408Z-dynamodb-iot-4-net-new-causes-the-dynamodb.md` Cause 2 reports the SAME missing assume-role validation for the `dynamoDBv2` action, under the service token `dynamodb__iot`. It does not carry either of the replay keys below and does not mention the `sqs` action, so Cause 1 here is not covered by it — but a fixer should expect one shared validation point in the CreateTopicRule handler to close both. The other open `iot__sqs` issues on file (20261127T130644Z, 20261207T131615Z, 20261207T133917Z) all concern the HTTPS data-plane publish path and name neither validation.

Cause 1 of 2: CreateTopicRule accepts an `sqs` action whose `roleArn` names a role IoT cannot assume.
AWS: recorded behavior only (the trust-policy check is not expressible in Smithy); Smithy: `CreateTopicRule` (POST /rules/{ruleName}) models `InvalidRequestException` with httpError 400. CreateTopicRule resolves each action's `roleArn` at create time and verifies the role's trust policy admits `iot.amazonaws.com` for `sts:AssumeRole`. A role whose trust policy names only some other principal — a different service, here lambda.amazonaws.com, or a role with no iot.amazonaws.com statement at all — is refused with HTTP 400 `InvalidRequestException` and a message built from a fixed head, the offending role ARN, and a fixed tail:
  head: `AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: `
  variable: the action's `roleArn` exactly as submitted
  tail: `.  If the role was just created or updated, please try again in a few seconds.` (note the two spaces after the period — AWS's wording, not a typo)
No rule is persisted by the refusal: ListTopicRules must not list that rule name, and the queue behind it must never receive a message. The positive control — an otherwise identical rule whose role DOES trust iot.amazonaws.com — is accepted, is listed, and delivers published messages to its queue.
Emulator: the create succeeds. It answers HTTP 200 with an empty body (content-length 0) and persists the rule. Replay output: `AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}}}` and `AssertionError: expected CreateTopicRule to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`.
Why: this validation exists to fail fast on a misconfigured role rather than leave a rule that silently drops every matching message at runtime. A client validated against the emulator ships a rule AWS would have refused outright, and the fault then appears only as missing data on the queue. The message's retry-after-propagation tail is what SDK wrappers and IaC providers key on to retry a just-created role, so neither the refusal nor the retry path is ever exercised; and because the rule IS persisted, the negative checks' later assertions (the rule absent from ListTopicRules, the queue's ApproximateNumberOfMessages/ApproximateNumberOfMessagesNotVisible both "0" through the calibrated absence window) are no longer meaningful either.
Fix: the CreateTopicRule handler's action validation in the iot service crate (and the same path used by ReplaceTopicRule/UpdateTopicRule) — for every action carrying a `roleArn`, resolve the role and verify its trust policy admits iot.amazonaws.com for sts:AssumeRole; on failure refuse with 400 InvalidRequestException and AWS's head/tail message around the submitted role ARN, persisting no rule.
Traces (failing check ids): iot__sqs.rule-sqs-action-with-a-role-iot-cannot-assume-is-rejected-and-never-delivers, iot__sqs.sqs-action-role-not-trusting-iot-rejected-while-its-trusted-twin-delivers.

Cause 2 of 2: CreateTopicRule accepts an `sqs` action whose `queueUrl` names a FIFO queue.
AWS: recorded behavior only; Smithy: `CreateTopicRule` models `InvalidRequestException` with httpError 400. The IoT `sqs` rule action does not support FIFO queues, and CreateTopicRule refuses a rule naming one at create time with HTTP 400 `InvalidRequestException` and the message `Sqs action does not support Sqs FIFO Queues.` — this message is entirely fixed text, with no value interpolated from the request. No rule is persisted: ListTopicRules for the rule's topic must not list it, and the FIFO queue must never receive a message (ApproximateNumberOfMessages and ApproximateNumberOfMessagesNotVisible both "0"). The positive control, an identical action naming a standard queue, is accepted and delivers the published body.
Emulator: the create succeeds, answering HTTP 200 with an empty body and persisting the rule. Replay output: `AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}}}`.
Why: an SQS FIFO queue requires a MessageGroupId on every send, which the IoT rule action cannot supply — that is why AWS refuses the rule up front. A client validated against the emulator deploys a rule that AWS would reject, and in a real account the rule either fails to deploy or delivers nothing; against the emulator it appears healthy. The refusal is also a documented, matchable sentence that tooling asserts on.
Fix: the CreateTopicRule handler's `sqs` action validation in the iot service crate (and ReplaceTopicRule/UpdateTopicRule) — detect a FIFO queue from the action's `queueUrl` (its queue name ends in `.fifo`, and/or the queue's FifoQueue attribute) and refuse with 400 InvalidRequestException and exactly `Sqs action does not support Sqs FIFO Queues.`, persisting no rule.
Traces (failing check id): iot__sqs.sqs-action-naming-a-fifo-queue-rejected-while-a-standard-queue-rule-delivers.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 334/404 passed; 70 failures, 64 of them marked OWNED by an open issue or ALREADY FILED against an unimplemented stub. The service line reads `iot__sqs 6/10 (60%) 4 failed`; of the four failures under the `### iot__sqs` heading, one is OWNED (20261207T133917Z) and these three carry no owner.

Cause 1 — unassumable / untrusting action role accepted at create.
  check iot__sqs.sqs-action-role-not-trusting-iot-rejected-while-its-trusted-twin-delivers
    Setup: two IAM roles with identical sqs:SendMessage permission on the queue; one trusts iot.amazonaws.com (control), the twin trusts only another service.
    The control rule is created, is the only name ListTopicRules reports for the topic, and delivers the published body — those legs pass.
    request: CreateTopicRule(ruleName=<refused>, topicRulePayload={sql, actions:[{sqs:{queueUrl, roleArn: <untrusting twin>, useBase64: false}}]}, tags=...)
    expected: ("InvalidRequestException", "AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: <that role arn>.  If the role was just created or updated, please try again in a few seconds.") at HTTP 400
    actual:   HTTP 200, empty body (content-length 0), rule persisted
    AssertionError: expected CreateTopicRule to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}
    Not reached, therefore ungraded: the topic listing holding only the trusted rule, and one publish yielding exactly one message on the queue.
  check iot__sqs.rule-sqs-action-with-a-role-iot-cannot-assume-is-rejected-and-never-delivers
    Same defect from the other direction: a role IoT cannot assume, with an accepted IoT-trusting control rule as the positive control.
    expected: code == "InvalidRequestException"; message.startswith("AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: "); message.endswith(".  If the role was just created or updated, please try again in a few seconds."); the untrusted role's ARN present in the message
    actual:   HTTP 200, empty body
    AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}
    Not reached, therefore ungraded: refused_rule absent from ListTopicRules while control_rule is present; the control queue receiving exactly the probe body; the refused rule's queue staying empty across a window of 3x the measured control latency (10 s floor) with ApproximateNumberOfMessages/ApproximateNumberOfMessagesNotVisible == ("0", "0").

Cause 2 — FIFO queue accepted as an sqs action target.
  check iot__sqs.sqs-action-naming-a-fifo-queue-rejected-while-a-standard-queue-rule-delivers
    Setup: a standard queue and a <name>.fifo queue, plus a role trusting iot.amazonaws.com with SendMessage on both. The standard-queue rule is created and delivers the published body {"probe": <token>} — that leg passes.
    request: CreateTopicRule(ruleName=<refused>, topicRulePayload with one sqs action whose queueUrl is the FIFO queue's URL, same roleArn)
    expected: ("InvalidRequestException", "Sqs action does not support Sqs FIFO Queues.") at HTTP 400 — the message is entirely fixed text
    actual:   HTTP 200, empty body (content-length 0), rule persisted
    AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}
    Not reached, therefore ungraded: ListTopicRules(topic) holding only the standard-queue rule, and the FIFO queue reporting ApproximateNumberOfMessages/ApproximateNumberOfMessagesNotVisible both "0".

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All three checks are listed under the `### iot__sqs` heading; one of the four failures there is OWNED by 20261207T133917Z and is not part of this issue.

Cause 1 — assume-role validation on the sqs action (checks iot__sqs.sqs-action-role-not-trusting-iot-rejected-while-its-trusted-twin-delivers, iot__sqs.rule-sqs-action-with-a-role-iot-cannot-assume-is-rejected-and-never-delivers):
1. CreateQueue a standard queue; note its URL.
2. CreateRole A with a trust policy allowing sts:AssumeRole to Service iot.amazonaws.com, and CreateRole B identical except its trust policy names only another service (e.g. lambda.amazonaws.com). Attach the same inline policy granting sqs:SendMessage on the queue to both.
3. CreateTopicRule(ruleName=<control>, topicRulePayload={sql: "SELECT * FROM '<topic>'", awsIotSqlVersion: "2016-03-23", ruleDisabled: false, actions: [{sqs: {queueUrl: <url>, roleArn: <A>, useBase64: false}}]}) — assert accepted, and that ListTopicRules(topic=<topic>) reports it.
4. CreateTopicRule(ruleName=<refused>, same payload but roleArn=<B>). Assert HTTP 400 InvalidRequestException whose message is exactly the fixed head "AWS IoT (iot.amazonaws.com) is unable to assume role (sts:AssumeRole) on resource: " + role B's ARN + the fixed tail ".  If the role was just created or updated, please try again in a few seconds." (two spaces after the period). The emulator answers HTTP 200 with an empty body.
5. Assert ListTopicRules does NOT list <refused> while it does list <control>.
6. DescribeEndpoint(endpointType="iot:Data-ATS"), then Publish a JSON body to <topic>. Assert the control queue receives exactly that body (one message per publish), and that the queue behind the refused rule receives nothing across a window of at least 3x the measured control publish-to-queue latency (10 s floor), with GetQueueAttributes reporting ApproximateNumberOfMessages == "0" and ApproximateNumberOfMessagesNotVisible == "0".
7. Regression guard: a rule whose role DOES trust iot.amazonaws.com must still be accepted and still deliver.

Cause 2 — FIFO queue rejection (check iot__sqs.sqs-action-naming-a-fifo-queue-rejected-while-a-standard-queue-rule-delivers):
8. CreateQueue a standard queue and a second queue named <base>.fifo with FifoQueue=true. Create a role trusting iot.amazonaws.com granting sqs:SendMessage on both.
9. CreateTopicRule(ruleName=<standard rule>) with one sqs action whose queueUrl is the STANDARD queue's URL — assert accepted.
10. CreateTopicRule(ruleName=<refused>) with an otherwise identical sqs action whose queueUrl is the FIFO queue's URL. Assert the response is exactly ("InvalidRequestException", "Sqs action does not support Sqs FIFO Queues.") at HTTP 400 — the whole message is fixed text, nothing interpolated. The emulator answers HTTP 200 with an empty body.
11. Assert ListTopicRules(topic=<topic>) lists only <standard rule>.
12. Publish a JSON body to the topic; assert the standard queue receives it, and that GetQueueAttributes on the FIFO queue reports ApproximateNumberOfMessages == "0" and ApproximateNumberOfMessagesNotVisible == "0".

13. Both causes must pass before closing.
