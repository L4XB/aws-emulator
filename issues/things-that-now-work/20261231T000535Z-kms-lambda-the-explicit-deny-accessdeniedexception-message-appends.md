Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__lambda.kms-key-policy-deny-overrides-lambda-identity-allow
Issue-Key: kms__lambda.kms-key-policy-deny-overrides-lambda-identity-allow|run#14|AssertionError|assert refused == expected, f"expected {expected!r} on the denied key, got {after['denied']!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 46b57964f8e6e86703eea7f5efc82212ec6615c5

# kms__lambda: the explicit-deny AccessDeniedException message appends a trailing period AWS does not emit (Decrypt from a Lambda execution role)

> _Note: this issue was identified against the code base at commit `46b57964f8e6e86703eea7f5efc82212ec6615c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
One cause.

Cause 1 of 1: when a KMS key policy's explicit Deny refuses kms:Decrypt for a Lambda execution role that holds an identity-based Allow, the AccessDeniedException message the emulator serves ends with a '.', which real AWS does not emit. Failing check: kms__lambda.kms-key-policy-deny-overrides-lambda-identity-allow.

AWS: recorded behavior only for the wording — AccessDeniedException is NOT a modeled error on Decrypt. Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json) binds Decrypt only to DependencyTimeoutException, DisabledException, DryRunOperationException, IncorrectKeyException, InvalidCiphertextException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException and NotFoundException, so the refusal comes from the authorization layer and only the recording states its text. The recorded AWS refusal is HTTP 400, Error.Code 'AccessDeniedException', Error.Message with NO terminating punctuation:

    User: <caller-arn> is not authorized to perform: <action> on resource: <key-arn> with an explicit deny in a resource-based policy

Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy'; the sentence ENDS at 'policy'. Variable parts from the request/state: <caller-arn> is the assumed-role session ARN of the calling principal (here the Lambda execution role's session), <action> is the refused IAM action (kms:Decrypt), <key-arn> is the ARN of the CMK named by KeyId. The role name, function name and key id in the replay output are one run's generated values filling the template, not part of it.

Emulator: the refusal itself is right — Encrypt still succeeds, Decrypt is denied, the code is AccessDeniedException, the resource-based-policy attribution is right, and all variable parts match — but a '.' is appended, so the message reads '... with an explicit deny in a resource-based policy.'. The expected and observed strings differ in exactly that one character.

Why: an explicit Deny and a plain missing permission both surface as AccessDeniedException, so in-function code (and the tooling around it) tells them apart only by matching the message's trailing clause. A Lambda that classifies its own KMS refusal — to decide between failing fast on a policy misconfiguration and retrying — matches ' with an explicit deny in a resource-based policy' against AWS, finds no match here, and takes the wrong branch.

Fix: the shared KMS authorization-denial message formatter that renders the explicit-deny AccessDeniedException (the common refusal/serializer path behind the cryptographic operation handlers) must not terminate the sentence with a period. NOTE: open issue 20261230T143004Z-kms-secretsmanager-kms-explicit-deny-accessdeniedexception-message-carries-a-trailing.md records the same formatter defect but is filed under service kms__secretsmanager and carries only that check's replay key; the suite reports this check as unowned.

Traces: kms__lambda.kms-key-policy-deny-overrides-lambda-identity-allow — the in-function Decrypt against the denied key is refused with the right code but the message comparison fails on the trailing period.

## Evidence
Check: kms__lambda.kms-key-policy-deny-overrides-lambda-identity-allow — verdict mismatch
AssertionError at check_kms__lambda_kms_key_policy_deny_overrides_lambda_identity_allow.py:413
  expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy')
  got      {'encrypt_ok': True, 'decrypt_denied': True, 'decrypt_code': 'AccessDeniedException', 'decrypt_message': 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.'}

encrypt_ok, decrypt_denied and decrypt_code all match AWS; the role, session and key id shown are the run's generated values filling the template. The sole divergence is the '.' appended after 'policy'.

## Steps to Reproduce
1. Create an IAM role for a Lambda function and attach an identity policy allowing kms:Encrypt and kms:Decrypt on '*'.
2. kms:CreateKey a SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT CMK; PutKeyPolicy with the default statement plus Effect Deny, Principal {"AWS": <the role ARN>}, Action 'kms:Decrypt', Resource '*'.
3. Deploy a Lambda function with that execution role that calls kms:Encrypt then kms:Decrypt against the CMK and returns the outcome and any Error.Code/Error.Message.
4. Invoke the function. Encrypt succeeds; Decrypt is refused HTTP 400 AccessDeniedException (correct) — the key-policy Deny correctly overrides the identity Allow.
5. Compare the returned Error.Message to AWS's sentence. Observed: ends '...with an explicit deny in a resource-based policy.'; AWS ends '...with an explicit deny in a resource-based policy' with no period.
