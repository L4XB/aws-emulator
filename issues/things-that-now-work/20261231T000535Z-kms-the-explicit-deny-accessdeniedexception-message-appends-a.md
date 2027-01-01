Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.deploy-kms-key-with-policy-cfn-enforced kms.key-policy-encryption-context-condition-gates-decrypt
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.deploy-kms-key-with-policy-cfn-enforced|run#14|AssertionError|assert err.get("Message") == expected_message, (
Issue-Key: kms.key-policy-encryption-context-condition-gates-decrypt|run#21|AssertionError|assert denial["Message"] == deny_message, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 46b57964f8e6e86703eea7f5efc82212ec6615c5

# kms: the explicit-deny AccessDeniedException message appends a trailing period AWS does not emit (Decrypt)

> _Note: this issue was identified against the code base at commit `46b57964f8e6e86703eea7f5efc82212ec6615c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
One cause.

Cause 1 of 1: the AccessDeniedException message the emulator serves when a KMS key policy's explicit Deny refuses kms:Decrypt terminates with a '.', which real AWS does not emit. Failing checks: kms.deploy-kms-key-with-policy-cfn-enforced, kms.key-policy-encryption-context-condition-gates-decrypt.

AWS: recorded behavior only for the wording — AccessDeniedException is NOT a modeled error on this operation. Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json) binds Decrypt only to DependencyTimeoutException, DisabledException, DryRunOperationException, IncorrectKeyException, InvalidCiphertextException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException and NotFoundException, so the authorization refusal is produced by the authorization layer and only the recording states its text. The recorded AWS refusal is HTTP 400 with Error.Code 'AccessDeniedException' and Error.Message, with NO terminating punctuation:

    User: <caller-arn> is not authorized to perform: <action> on resource: <key-arn> with an explicit deny in a resource-based policy

Fixed text (the requirement): 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy', and the sentence ENDS at 'policy'. Variable parts taken from the request and from emulator state: <caller-arn> is the calling principal's ARN (the value sts:GetCallerIdentity returns for the caller), <action> is the IAM action of the operation being refused (kms:Decrypt here), <key-arn> is the ARN of the CMK named by the request's KeyId. The particular account number, user name and key id in the replay output are one run's values filling that template and are not part of it.

Emulator: the status (400), the error code (AccessDeniedException), the decision to refuse, and every variable part of the message are correct, but the formatter appends a '.' so the served message reads '... with an explicit deny in a resource-based policy.' instead of '... with an explicit deny in a resource-based policy'. In both failing checks the expected and observed strings differ in exactly that one final character.

Why: AccessDeniedException is the SAME error code for an explicit Deny and for a plain missing permission, so a client distinguishes the two only by matching the trailing clause of the message. Deny-attribution logic, policy-debugging tooling and incident triage that exact- or suffix-matches ' with an explicit deny in a resource-based policy' against AWS gets no match here and silently misclassifies an explicit-Deny refusal as a missing-permission one.

Fix: the shared KMS authorization-denial message formatter that renders the explicit-deny AccessDeniedException (the common refusal/serializer path used by the cryptographic operation handlers, not any single operation's handler) must not terminate the sentence with a period. NOTE: open issue 20261230T143004Z-kms-secretsmanager-kms-explicit-deny-accessdeniedexception-message-carries-a-trailing.md describes the same formatter defect but is filed under service kms__secretsmanager and carries only that check's replay key; it does not cover the two checks listed here, which the suite reports as unowned under the 'kms' heading.

Traces: kms.deploy-kms-key-with-policy-cfn-enforced (a CFN-deployed AWS::KMS::Key whose KeyPolicy contains an explicit Deny of kms:Decrypt; the Decrypt is correctly refused, the message comparison fails on the trailing period) and kms.key-policy-encryption-context-condition-gates-decrypt (a key policy Deny conditioned on kms:EncryptionContext gates Decrypt; same single-character divergence).

## Evidence
Check: kms.deploy-kms-key-with-policy-cfn-enforced — verdict mismatch
AssertionError at check_kms_deploy_kms_key_with_policy_cfn_enforced.py:103
  expected 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy'
  got      'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.'

Check: kms.key-policy-encryption-context-condition-gates-decrypt — verdict mismatch
AssertionError at check_kms_key_policy_encryption_context_condition_gates_decrypt.py:131
  expected 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy'
  got      'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.'

In both, Error.Code (AccessDeniedException) and the HTTP status match AWS; the account, user name and key id shown are the run's values filling the message template. The only divergence is the '.' the emulator appends after 'policy'.

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT CMK (directly, or via a CloudFormation AWS::KMS::Key whose Properties.KeyPolicy carries the statements below). Note KeyId and Arn.
2. Set the key policy to: statement 1 Effect Allow, Principal {"AWS": <caller-principal-arn>}, Action 'kms:*', Resource '*'; statement 2 Effect Deny, Principal {"AWS": <caller-principal-arn>}, Action 'kms:Decrypt', Resource '*'.
3. kms:Encrypt(KeyId=<key-id>, Plaintext=...) — succeeds (positive control, the Allow covers it).
4. kms:Decrypt(KeyId=<key-id>, CiphertextBlob=<the ciphertext from step 3>). It is refused HTTP 400 AccessDeniedException (correct).
5. Compare Error.Message to AWS's sentence. Observed: ends '...with an explicit deny in a resource-based policy.'; AWS ends '...with an explicit deny in a resource-based policy' with no period.
6. The same divergence reproduces when the Deny is conditioned on kms:EncryptionContext instead of being unconditional.
