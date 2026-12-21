Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule
Issue-Key: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# kms__scheduler__sqs: CreateSchedule with a customer-managed key is not authorized against the key policy, so a schedule the key's condition excludes is accepted

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: EventBridge Scheduler does not evaluate the KMS key policy when a schedule names KmsKeyArn.

AWS: Smithy: CreateSchedule takes KmsKeyArn (pattern ^arn:aws[a-z-]*:kms:...:(key|alias)/...$) and models ValidationException (400) and ResourceNotFoundException. Recorded behaviour: creating a schedule encrypted with a customer-managed key makes Scheduler call KMS under the caller's request context; when the key policy grants the Scheduler principal only for one schedule ARN (a kms:EncryptionContext / ArnLike condition naming that schedule), a sibling schedule under the same key is refused and no schedule is created, while the named schedule is accepted and delivers.

Emulator: the sibling CreateSchedule returned HTTP 200 with `ScheduleArn: arn:aws:scheduler:<region>:<account>:schedule/default/<sibling>` — the key policy condition was never consulted.

Why: a client that scopes a KMS key to exactly one schedule gets additional schedules created under that key anyway, so the key policy it relies on for isolation does not hold and a negative test on it cannot pass.

Fix: the CreateSchedule handler's KMS authorization in Scheduler — call KMS with the schedule's encryption context and surface the key policy's denial as the refusal, creating nothing.

Traces: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule.

## Evidence
Expected: CreateSchedule for the sibling refused (nothing created) because the key policy's condition names only the admitted schedule's ARN.
Actual: AssertionError: the call was expected to be refused but returned {'HTTPStatusCode': 200, 'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-xsvc-ctx-sibling-<id>'}.

## Steps to Reproduce
1. Create a KMS key whose policy grants the Scheduler principal only when the encryption context / resource names one specific schedule ARN.
2. CreateSchedule with that name and KmsKeyArn set — accepted.
3. CreateSchedule with a sibling name and the same KmsKeyArn — returns 200 instead of being refused.
