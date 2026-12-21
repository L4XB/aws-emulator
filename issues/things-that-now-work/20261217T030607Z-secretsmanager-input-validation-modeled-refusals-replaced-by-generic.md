Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-secret-id-over-1024-characters-exceeds-size-limit
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-secret-id-over-1024-characters-exceeds-size-limit secretsmanager-create-secret-name-and-rotation-rule-refusals secretsmanager-create-secret-refusal-precedence secretsmanager-associate-cross-account-replica-restriction-enum secretsmanager-delete-resource-policy-policy-name-length-bounds
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|DescribeSecret|4xx->4xx|$.Message
Issue-Key: secretsmanager|DescribeSecret|4xx->4xx|$.__type
Issue-Key: secretsmanager|DeleteResourcePolicy|4xx->4xx|$.__type
Issue-Key: secretsmanager|CreateSecret|4xx->4xx|$.__type
Issue-Key: secretsmanager|RotateSecret|4xx->4xx|$.Message
Issue-Key: secretsmanager|AssociateCrossAccountReplica|4xx->4xx|$.message
Issue-Key: secretsmanager|DeleteResourcePolicy|4xx->4xx|$.message
Issue-Related: 20261217T030607Z-secretsmanager-replication-replica-region-refusals-are-emulator-authored.md
Issue-Related: 20261217T030607Z-secretsmanager-resource-policy-operations-wrong-refusal-messages-and.md
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager input validation: modeled refusals replaced by generic ValidationException and mis-ordered messages

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecret

## Description
Six net-new root causes in secretsmanager's request-validation layer: modeled refusals are answered as a generic framework ValidationException, and the constraint-violation messages that are produced are assembled in the wrong order or with the wrong wording. None was marked ALREADY FILED or OWNED.

Cause 1 of 6: an over-long SecretId is answered as ValidationException instead of InvalidParameterException.
AWS: Smithy SecretIdType carries @length 1..2048, but Secrets Manager additionally refuses a SecretId longer than 1024 characters with HTTP 400, __type InvalidParameterException and the fixed message "SecretId exceeds size limit." (recorded behavior only for the 1024 threshold — the model states the 2048 bound, the recording states the refusal). The refusal is the same on every operation taking SecretId.
Emulator: it answers HTTP 400 with __type ValidationException and no Message member at all.
Why: ValidationException is not in this service's error set, so no SDK error class matches it, the caller gets an unmodeled error with no message to act on, and `except InvalidParameterException` handlers do not fire.
Fix: the shared SecretId validation that runs ahead of the operation handlers — apply the service's own size check and raise InvalidParameterException with AWS's sentence rather than falling through to the generic constraint validator.
Traces: secretsmanager-secret-id-over-1024-characters-exceeds-size-limit#task#4 (cluster also covers task#5..task#9 of that fixture, i.e. the same refusal on six operations).

Cause 2 of 6: DeleteResourcePolicy answers the same over-long SecretId as ValidationException.
AWS: as Cause 1 — HTTP 400, InvalidParameterException, "SecretId exceeds size limit."
Emulator: HTTP 400 with __type ValidationException and no Message.
Why: same as Cause 1, on the resource-policy path.
Fix: same shared SecretId validation, reached from DeleteResourcePolicy.
Traces: secretsmanager-secret-id-over-1024-characters-exceeds-size-limit#task#12.

Cause 3 of 6: CreateSecret answers an invalid secret name as ValidationException.
AWS: CreateSecret refuses a Name that does not satisfy the secret-name rules with HTTP 400, __type InvalidParameterException and the fixed message "You provided an invalid name for the secret." (the offending name is not interpolated).
Emulator: HTTP 400 with __type ValidationException and no Message member.
Why: the create path returns an error class the SDK cannot map and no human-readable cause, so a client cannot distinguish a bad name from any other validation failure.
Fix: CreateSecret's Name validation — raise the service's InvalidParameterException with AWS's sentence.
Traces: secretsmanager-create-secret-name-and-rotation-rule-refusals#task#2 (cluster also covers secretsmanager-create-secret-refusal-precedence#task#4, task#5, task#7, task#11).

Cause 4 of 6: the rotation-interval refusal is worded by the emulator.
AWS: RotateSecret refuses RotationRules whose automatic rotation would run more often than every 4 hours with HTTP 400 and the message "Rate in hour should be least 4 and less than 24." — entirely fixed text (the 4 and 24 are the documented bounds, not request values).
Emulator: it answers "ScheduleExpression must schedule a rotation no more often than every 4 hours."
Why: a client matching AWS's text does not recognise the refusal, and the emulator's sentence names a different member than AWS's does.
Fix: the RotationRules validation in the RotateSecret handler's message construction.
Traces: secretsmanager-create-secret-name-and-rotation-rule-refusals#task#6 (cluster also covers task#7).

Cause 5 of 6: the enum constraint message lists the allowed values in the wrong order.
AWS: AssociateCrossAccountReplica's ReplicaRestriction targets ReplicaRestrictionType. An unmodeled value is refused HTTP 400 with the framework constraint message "1 validation error detected: Value '<value>' at 'replicaRestriction' failed to satisfy constraint: Member must satisfy enum value set: [NoRestriction, SameOrg]" — the sentence frame and the bracketed value set are fixed text (the set is rendered in that order; recorded behavior only, the model declares the members as SameOrg, NoRestriction), while the rejected value comes from the request.
Emulator: it renders the set as "[SameOrg, NoRestriction]".
Why: a client asserting on the refusal text (and anything diffing API error output) sees a mismatch on every enum violation of this member.
Fix: the enum constraint-violation renderer in the request validator — emit the value set in AWS's order.
Traces: secretsmanager-associate-cross-account-replica-restriction-enum#task#2.

Cause 6 of 6: multiple constraint violations on one member are reported in the wrong order.
AWS: when a DeleteResourcePolicy PolicyName violates both its pattern (^[0-9A-Za-z\\-\\_]+$) and its @length 1..64 minimum, the refusal is "2 validation errors detected: Value '<value>' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9A-Za-z\\-\\_]+; Value '<value>' at 'policyName' failed to satisfy constraint: Member must have length greater than or equal to 1" — the pattern violation is reported first, then the length violation; the frame is fixed text and the value comes from the request.
Emulator: it emits the same two violations with length first and pattern second.
Why: the message differs from AWS for every multi-violation request, breaking assertions and log comparisons that quote the full validation string.
Fix: the constraint-violation ordering in the request validator (pattern before length for a single member).
Traces: secretsmanager-delete-resource-policy-policy-name-length-bounds#task#3.

## Evidence
Cause 1 (secretsmanager-secret-id-over-1024-characters-exceeds-size-limit#task#4): $.__type expected "InvalidParameterException", got "ValidationException"; $.Message expected "SecretId exceeds size limit.", got no member at all (status 400 both sides).
Cause 2 (#task#12): identical — ValidationException with no Message where InvalidParameterException "SecretId exceeds size limit." is expected.
Cause 3 (secretsmanager-create-secret-name-and-rotation-rule-refusals#task#2): $.__type expected "InvalidParameterException", got "ValidationException"; $.Message expected "You provided an invalid name for the secret.", got none.
Cause 4 (#task#6): $.Message expected "Rate in hour should be least 4 and less than 24.", got "ScheduleExpression must schedule a rotation no more often than every 4 hours."
Cause 5 (secretsmanager-associate-cross-account-replica-restriction-enum#task#2): $.message expected "...Member must satisfy enum value set: [NoRestriction, SameOrg]", got "...Member must satisfy enum value set: [SameOrg, NoRestriction]".
Cause 6 (secretsmanager-delete-resource-policy-policy-name-length-bounds#task#3): $.message expected the pattern violation then the length violation; got the length violation then the pattern violation.

## Steps to Reproduce
Cause 1: CreateSecret, then DescribeSecret (and GetSecretValue, DeleteSecret, …) with a SecretId longer than 1024 characters.
Cause 2: DeleteResourcePolicy with the same over-long SecretId.
Cause 3: CreateSecret with a Name that violates the secret-name rules.
Cause 4: RotateSecret with RotationRules whose schedule rotates more often than every 4 hours.
Cause 5: AssociateCrossAccountReplica(..., ReplicaRestriction="AnyOrg").
Cause 6: DeleteResourcePolicy(SecretId, PolicyName="") — both the pattern and the minimum-length violations are reported, in the wrong order.
