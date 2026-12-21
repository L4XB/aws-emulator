Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses__sns__sqs.pending-address-identity-topic-is-bypassed-for-its-verified-domain
Issue-Key: ses__sns__sqs.pending-address-identity-topic-is-bypassed-for-its-verified-domain|_drain#17|Timeout|for msg in sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=1).get(
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ses__sns__sqs: the pending-address-identity send under a verified domain reaches no verdict — no SES notification or configuration-set event settles in the budget

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
Cause 1 of 1 — the SES notification/event path for a pending address identity under a verified domain never settles.
AWS: a send from a pending ADDRESS identity whose DOMAIN is verified goes out under the domain — the domain is the mail's sourceArn — so the address's Delivery topic receives SES's setup notice but NOT the send's delivery notification, while a configuration set destination on the same send does receive its event.
Emulator: recorded behavior only — the check is cut at the 60 s ceiling with nothing observed, so neither the setup notice, nor the absence of the send notification, nor the configuration-set event can be told apart.
Why: a client cannot determine which identity a send is attributed to, nor which of its notification destinations receives an event; the identity-precedence rule is unobservable, so a sender wiring bounce/delivery handling on an address identity under a verified domain gets no signal at all.
Fix: whichever of the two publish paths never settles — the SES identity-notification publish for the address identity and the configuration-set event destination publish for the send.
Traces: ses__sns__sqs.pending-address-identity-topic-is-bypassed-for-its-verified-domain.

## Evidence
Check timed out after 60.0s with no notification or configuration-set event observed on the subscribed queues.

## Steps to Reproduce
1. Verify a domain identity, request verification for an address in that domain (left pending), and set a Delivery topic on the address identity with a queue subscribed.
2. Create a configuration set with an SNS event destination and a second subscribed queue.
3. SendEmail from that address through the configuration set and wait for events — nothing arrives on either queue inside the budget.
