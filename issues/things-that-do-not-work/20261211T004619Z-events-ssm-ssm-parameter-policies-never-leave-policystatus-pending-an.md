Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry
Issue-Key: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry|run#32|AssertionError|assert statuses == {by_hours: want, by_days: want}, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.ssm#AmazonSSM
Issue-Commit: 90ee453a5a6f9092a083fef9794b943e0992df05

# ssm parameter policies never leave PolicyStatus "Pending": an ExpirationNotification whose Policy Action event has already been emitted is still reported Pending by DescribeParameters

> _Note: this issue was identified against the code base at commit `90ee453a5a6f9092a083fef9794b943e0992df05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeParameters

## Description
Cause 1 of 1: an SSM Advanced-tier parameter's inline policy status is frozen at "Pending" and is never advanced to "Finished" once the policy action has actually been carried out.

AWS: Smithy (com.amazonaws.ssm) ParameterInlinePolicy.PolicyStatus documents the state machine explicitly — "The status of the policy. Policies report the following statuses: Pending (the policy hasn't been enforced or applied yet), Finished (the policy was applied), Failed (the policy wasn't applied), or InProgress (the policy is being applied now)." An ExpirationNotification policy's action is the emission of the `Parameter Store Policy Action` event (source `aws.ssm`, detail.policy-type `ExpirationNotification`, detail.action-status `SUCCESS`) on the default EventBridge bus at expiry-minus-lead-time. Once that notification has been delivered the policy HAS been applied, so DescribeParameters (and GetParameters/DescribeParameters' ParameterMetadata.Policies list) reports that policy's PolicyStatus as "Finished". The sibling Expiration policy on the same parameter has not yet come due, so it correctly remains "Pending". The parameter itself still exists and still holds its value — an ExpirationNotification is informational and deletes nothing.

Emulator: the emulator DOES emit the policy action event correctly — the check's envelope, resources, account, detail.policy-type, detail.parameter-type, detail.action-status=SUCCESS, detail.policy-content and event-time-before-expiry assertions all passed for both the Hours-unit and the Days-unit parameter, and both parameters are still readable with their original value afterwards. But DescribeParameters keeps reporting `{"Expiration": "Pending", "ExpirationNotification": "Pending"}` for both parameters, polled repeatedly for up to 120 s after the notification was observed. Expected per parameter: `{"ExpirationNotification": "Finished", "Expiration": "Pending"}`. So every inline policy on a parameter is reported with the literal initial status regardless of whether its action has run.

Why: a client cannot tell from the Parameter Store API whether a policy has fired. Operators and automation that poll DescribeParameters to confirm an expiration-notification has gone out (or to find policies stuck InProgress/Failed) see "Pending" forever and conclude the notification never fired, even though it did; conversely nothing can ever be observed as "Finished" or "Failed", so the entire Pending/InProgress/Finished/Failed vocabulary modeled on ParameterInlinePolicy collapses to one value and policy-health monitoring is impossible. Because the status is per-policy, this also hides WHICH of several policies on one parameter has already run.

Fix: the ssm service crate's parameter-policy state and its projection — the periodic policy-enforcement/scan path that fires an ExpirationNotification must record the transition on the stored parameter's inline-policy entry (Pending -> InProgress -> Finished, or Failed when the action could not be delivered), and the ParameterMetadata.Policies serializer used by DescribeParameters must read that recorded status instead of emitting a constant "Pending". Expiration-policy status must advance by the same mechanism when its own action runs.

Traces: behavioral check events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry, which fails only at its closing DescribeParameters status assertion (`AssertionError: after the notification the policy statuses were {... 'Expiration': 'Pending', 'ExpirationNotification': 'Pending'} ..., expected {'ExpirationNotification': 'Finished', 'Expiration': 'Pending'} each`) after every event-content assertion has passed.

## Evidence
Check: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry

Setup (general form): two Advanced-tier String parameters are PutParameter'd, each with two inline policies — {"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":<expiry>}} and {"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":"1","Unit":"Hours"}} (and the same with Unit "Days" on the second parameter), with the expiry placed so the notification falls due shortly. An EventBridge rule on source `aws.ssm` / detail-type `Parameter Store Policy Action` forwards to an SQS queue.

Observed to be CORRECT: both Policy Action events arrive, with source `aws.ssm`, detail-type `Parameter Store Policy Action`, resources == [the parameter ARN], detail.policy-type == "ExpirationNotification", detail.parameter-type == "String", detail.action-status == "SUCCESS", detail.policy-content round-tripping the written policy, and event time strictly before the configured expiry. Both parameters still return their value afterwards.

DIVERGENCE — DescribeParameters ParameterMetadata.Policies[].PolicyStatus:
  expected, per parameter: {"ExpirationNotification": "Finished", "Expiration": "Pending"}
  actual,   per parameter: {"ExpirationNotification": "Pending",  "Expiration": "Pending"}
Re-polled every 2 s for up to 120 s after the notification was observed; the status never changes.

Raw assertion text from the replay (the `/sim2real-xsvc-exp-<nonce>/hours` and `/.../days` names are this run's generated parameter names, not part of the requirement; the requirement is the status map per parameter):
  AssertionError: after the notification the policy statuses were {'/sim2real-xsvc-exp-12ea04003abd/days': {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'}, '/sim2real-xsvc-exp-12ea04003abd/hours': {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'}}, expected {'ExpirationNotification': 'Finished', 'Expiration': 'Pending'} each

Model citation: Smithy com.amazonaws.ssm, shape ParameterInlinePolicy, member PolicyStatus — "Policies report the following statuses: Pending (the policy hasn't been enforced or applied yet), Finished (the policy was applied), Failed (the policy wasn't applied), or InProgress (the policy is being applied now)."

Note: this is a state/representation divergence, not a per-run-value difference — no timestamp, request id or generated name is being asserted; only the PolicyStatus enum value.

## Steps to Reproduce
1. Create an EventBridge rule on the default bus with pattern {"source":["aws.ssm"],"detail-type":["Parameter Store Policy Action"]} and an SQS queue target whose queue policy allows events.amazonaws.com.
2. PutParameter an Advanced-tier String parameter with Policies = [{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"<now + 1h + 60s, ISO8601>"}}, {"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":"1","Unit":"Hours"}}] so the notification is due ~60 s out. Repeat with Unit "Days" and Timestamp now + 1 day + 60 s.
3. ReceiveMessage on the queue until the `Parameter Store Policy Action` event for each parameter arrives (it does, with detail.action-status SUCCESS).
4. Call DescribeParameters with ParameterFilters Key=Name Values=[both names] and read, per returned parameter, {p.Policies[i].PolicyType: p.Policies[i].PolicyStatus}.
5. Observe {"Expiration":"Pending","ExpirationNotification":"Pending"}; AWS reports {"Expiration":"Pending","ExpirationNotification":"Finished"} once the notification has been emitted. Re-poll for 120 s — it never changes.
6. GetParameter both names: the values are still present, confirming the notification ran and the parameters were not expired, so "Pending" is not explained by the action not having happened.
