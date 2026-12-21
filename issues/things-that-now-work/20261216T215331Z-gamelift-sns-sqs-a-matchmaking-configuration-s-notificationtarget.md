Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift__sns__sqs.matchmaking-configuration-notification-target-receives-the-ticket-success-event gamelift__sns__sqs.matchmaking-configuration-without-notification-target-publishes-nothing-until-one-is-set
Issue-Key: gamelift__sns__sqs.matchmaking-configuration-notification-target-receives-the-ticket-success-event|run#30|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: gamelift__sns__sqs.matchmaking-configuration-without-notification-target-publishes-nothing-until-one-is-set|run#27|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.gamelift#GameLift com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# gamelift__sns__sqs: a matchmaking configuration's NotificationTarget never receives MatchmakingSucceeded (no matchmaking event is ever published)

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMatchmaking

## Description
Cause 1 of 1 — GameLift publishes no matchmaking events to the configured SNS notification target.
AWS: a matchmaking configuration created or updated with a NotificationTarget publishes the ticket's matchmaking events to that SNS topic — in particular a MatchmakingSucceeded event naming the ticket — as the ticket progresses; a configuration with no NotificationTarget publishes nothing until one is set, after which its events appear.
Emulator: no event of any type ever reaches a queue subscribed to the notification topic — in both checks the set of event types seen is empty for the whole wait.
Why: a client driving matchmaking from notifications (rather than polling DescribeMatchmaking) never learns that a ticket matched, so the event-driven path of a GameLift integration cannot run or be tested at all; the negative case (no target set) is also unverifiable, since nothing is published either way.
Fix: the matchmaking-event publish path in the GameLift matchmaking state machine, keyed on the configuration's NotificationTarget.
Traces: gamelift__sns__sqs.matchmaking-configuration-notification-target-receives-the-ticket-success-event, gamelift__sns__sqs.matchmaking-configuration-without-notification-target-publishes-nothing-until-one-is-set.

## Evidence
"no MatchmakingSucceeded event for the ticket reached the topic's queue; event types seen: []" and "the wired configuration's MatchmakingSucceeded never arrived; seen []".

## Steps to Reproduce
1. Create an SNS topic with an SQS queue subscribed, create a GameLift matchmaking configuration with NotificationTarget set to that topic (and a matchmaking rule set / fleet).
2. StartMatchmaking and wait for the ticket to succeed.
3. AWS publishes a MatchmakingSucceeded event naming the ticket to the topic; the emulator publishes nothing.
4. Repeat with NotificationTarget unset, then set it with UpdateMatchmakingConfiguration — still nothing is published.
