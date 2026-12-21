Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses__sns.identity-notification-topic-refuses-a-fifo-topic ses__sns.identity-notification-topic-refuses-a-topic-whose-policy-denies-ses
Issue-Key: ses__sns.identity-notification-topic-refuses-a-fifo-topic|run#20|AssertionError|assert "DeliveryTopic" not in final, f"a Delivery topic was stored after the refusal: {final!r}"
Issue-Key: ses__sns.identity-notification-topic-refuses-a-topic-whose-policy-denies-ses|_refusal#10|AssertionError|raise AssertionError(f"the call was accepted, answering {answer!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ses__sns: 2 net-new causes — GetIdentityNotificationAttributes reports unset topics as empty strings, and SetIdentityNotificationTopic accepts a topic whose policy denies SES

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityNotificationTopic

## Description
Two independent causes on SES's identity-notification surface.

Cause 1 of 2 — notification topics that were never set are reported as empty members.
AWS: GetIdentityNotificationAttributes reports a BounceTopic / ComplaintTopic / DeliveryTopic member ONLY for a notification type that actually has a topic; a type with no topic — including one whose SetIdentityNotificationTopic was just refused — is absent from the map entirely.
Emulator: the map carries ComplaintTopic '' and DeliveryTopic '' (empty strings) for types that have no topic, so after a refused Delivery write the response still announces a DeliveryTopic member.
Why: a client that tests for the presence of a member to decide whether a notification type is configured concludes it is configured (with an unusable empty ARN) and skips wiring it, or writes the empty string back into its own configuration.
Fix: the SES GetIdentityNotificationAttributes serializer (omit members with no stored topic).
Traces: ses__sns.identity-notification-topic-refuses-a-fifo-topic.

Cause 2 of 2 — a topic whose policy denies SES is accepted.
AWS: SetIdentityNotificationTopic validates that SES may publish to the topic; a topic whose access policy denies ses.amazonaws.com is refused with InvalidParameterValue and the message 'SNS topic <topic ARN> is invalid.' (fixed sentence, ARN from the request), and no topic is stored for that notification type.
Emulator: the call returns HTTP 200 and stores the topic.
Why: a mis-scoped topic policy is accepted at configuration time and silently swallows every bounce/complaint notification in production — the pre-flight that is supposed to catch it reports success.
Fix: the topic-policy publish-permission check in the SES SetIdentityNotificationTopic handler.
Traces: ses__sns.identity-notification-topic-refuses-a-topic-whose-policy-denies-ses.

## Evidence
Cause 1: "a Delivery topic was stored after the refusal: {'BounceTopic': 'arn:aws:sns:...', 'ComplaintTopic': '', 'DeliveryTopic': '', 'ForwardingEnabled': True, ...}" — AWS omits ComplaintTopic/DeliveryTopic entirely when no topic is set.
Cause 2: "the call was accepted, answering {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" — expected ('InvalidParameterValue', 'SNS topic <arn> is invalid.').

## Steps to Reproduce
1. Verify an email identity, set a Bounce topic, and call SetIdentityNotificationTopic for Delivery with a FIFO topic (refused); then GetIdentityNotificationAttributes — DeliveryTopic is present as ''.
2. Create a topic whose policy has Effect Deny for Principal ses.amazonaws.com on sns:Publish, then SetIdentityNotificationTopic(Identity=<address>, NotificationType='Bounce', SnsTopic=<that topic>) — accepted instead of refused.
