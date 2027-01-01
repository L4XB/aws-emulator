Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__stepfunctions.start-execution-cmk-key-denies-or-disabled-create-nothing kms__stepfunctions.stop-execution-cmk-error-cause-encrypted-survives-key-disabled-and-denied kms__stepfunctions.write-time-cmk-ops-caller-kms-deny-access-denied kms__stepfunctions.xsvc-sfn-express-cmk-start-sync-execution-key-policy-deny-and-disabled-key kms__stepfunctions.xsvc-sfn-get-execution-history-kms-deny-refuses-even-without-execution-data kms__stepfunctions.xsvc-sfn-kms-access-denied-mid-execution-fails-states-runtime
Issue-Key: kms__stepfunctions.start-execution-cmk-key-denies-or-disabled-create-nothing|run#16|AssertionError|assert _stable_session(_stable(message), role_name) == expected, (
Issue-Key: kms__stepfunctions.stop-execution-cmk-error-cause-encrypted-survives-key-disabled-and-denied|run#36|AssertionError|assert _stable(message) == expected, f"expected message {expected!r}; got {message!r}"
Issue-Key: kms__stepfunctions.write-time-cmk-ops-caller-kms-deny-access-denied|run#32|AssertionError|assert _stable(message) == expected_denial, f"expected message {expected_denial!r}, got {message!r}"
Issue-Key: kms__stepfunctions.xsvc-sfn-express-cmk-start-sync-execution-key-policy-deny-and-disabled-key|run#18|AssertionError|assert _stable(message) == expected_deny, (
Issue-Key: kms__stepfunctions.xsvc-sfn-get-execution-history-kms-deny-refuses-even-without-execution-data|run#27|AssertionError|assert _stable(msg) == expected_msg, f"expected message {expected_msg!r}, got {msg!r}"
Issue-Key: kms__stepfunctions.xsvc-sfn-kms-access-denied-mid-execution-fails-states-runtime|run#22|AssertionError|assert stabilized == expected_cause, f"expected cause {expected_cause!r}, got {full.get('cause')!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 46b57964f8e6e86703eea7f5efc82212ec6615c5

# kms__stepfunctions: the KMS explicit-deny message carried in Step Functions' KmsAccessDeniedException cause appends a trailing period AWS does not emit (6 checks)

> _Note: this issue was identified against the code base at commit `46b57964f8e6e86703eea7f5efc82212ec6615c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
One cause.

Cause 1 of 1: every Step Functions refusal that relays a KMS explicit-deny verdict for a customer-managed key — StartExecution, StartSyncExecution, StopExecution, GetExecutionHistory, the write-time CMK operations, and the mid-execution States.Runtime failure cause — carries a message whose KMS sentence ends with a '.', which real AWS does not emit. Failing checks: kms__stepfunctions.start-execution-cmk-key-denies-or-disabled-create-nothing, kms__stepfunctions.stop-execution-cmk-error-cause-encrypted-survives-key-disabled-and-denied, kms__stepfunctions.write-time-cmk-ops-caller-kms-deny-access-denied, kms__stepfunctions.xsvc-sfn-express-cmk-start-sync-execution-key-policy-deny-and-disabled-key, kms__stepfunctions.xsvc-sfn-get-execution-history-kms-deny-refuses-even-without-execution-data, kms__stepfunctions.xsvc-sfn-kms-access-denied-mid-execution-fails-states-runtime.

AWS: recorded behavior only for the wording — the text is the KMS authorization layer's verdict, which Step Functions wraps into its own refusal/cause and suffixes with the SDK's service framing. AccessDeniedException is NOT a modeled error on the KMS operations involved: Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json) binds GenerateDataKey to DependencyTimeoutException, DisabledException, DryRunOperationException, InvalidGrantTokenException, InvalidKeyUsageException, KeyUnavailableException, KMSInternalException, KMSInvalidStateException and NotFoundException; Decrypt to that set plus IncorrectKeyException and InvalidCiphertextException; DescribeKey only to DependencyTimeoutException, InvalidArnException, KMSInternalException and NotFoundException. The recorded AWS message is the KMS sentence followed, with ONE space, by the SDK framing:

    User: <caller-arn> is not authorized to perform: <action> on resource: <key-arn> with an explicit deny in a <policy-kind> policy (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)

Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a ', ' policy', then ' (Service: Kms, Status Code: 400, Request ID: ' and ') (SDK Attempt Count: '. Crucially the KMS sentence ENDS at 'policy' — no '.' separates it from the '(Service: Kms, ...)' framing. Variable parts from the request and state: <caller-arn> is the calling principal's ARN (an IAM user ARN or the assumed-role session ARN of the execution/caller role), <action> is the refused IAM action (kms:GenerateDataKey, kms:Decrypt or kms:DescribeKey depending on the operation), <key-arn> is the ARN of the CMK in the state machine's EncryptionConfiguration, <policy-kind> is 'resource-based' for a key-policy Deny and 'identity-based' for an identity-policy Deny, and <request-id>/<n> are per-run values. The specific role names, session ids, key ids and request ids in the replay output are one run's values filling this template.

Emulator: in all six checks the refusal, the HTTP status, the error code (KmsAccessDeniedException / AccessDeniedException as appropriate), the policy-kind attribution, the action and the key ARN are all correct, and the surrounding behavior (nothing created on a denied StartExecution, the encrypted error cause surviving a disabled key, GetExecutionHistory refusing even with no execution data) is correct. Only the message diverges: a '.' is appended to the KMS sentence, so it reads '... with an explicit deny in a resource-based policy. (Service: Kms, Status Code: 400, ...)' — and likewise '... in an identity-based policy. (Service: Kms, ...)' — instead of ending at 'policy' before the framing.

Why: an explicit Deny and a plain missing permission both surface under the same code, so a caller attributes the denial only by matching the clause before the '(Service: Kms, ...)' framing. Step Functions callers that parse the KmsAccessDeniedException message or the execution's failure Cause — to decide between failing a deployment on a policy misconfiguration and retrying a transient denial — match ' with an explicit deny in a resource-based policy' (or 'identity-based') immediately followed by ' (Service: Kms'; against the emulator the intervening '.' breaks that match and the refusal is misclassified.

Fix: the shared KMS authorization-denial message formatter that renders the explicit-deny refusal (the common refusal/serializer path behind the cryptographic operation handlers, whose text Step Functions relays verbatim into its KmsAccessDeniedException and into the execution failure Cause) must not terminate the sentence with a period. One formatter serves the kms:GenerateDataKey, kms:Decrypt and kms:DescribeKey refusals and both the resource-based and identity-based variants, so all of them change together. NOTE: open issue 20261230T143004Z-kms-secretsmanager-kms-explicit-deny-accessdeniedexception-message-carries-a-trailing.md records the same formatter defect but is filed under service kms__secretsmanager with only that check's replay key; the suite reports all six checks here as unowned.

Traces: the six checks listed above — two on the resource-based Deny of kms:GenerateDataKey/kms:Decrypt at StartExecution/StopExecution, one on an identity-based Deny of kms:DescribeKey at write time, one on StartSyncExecution for an EXPRESS machine, one on GetExecutionHistory, and one on the mid-execution States.Runtime failure cause.

## Evidence
All six kms__stepfunctions checks fail on the same single-character difference (verdict: mismatch in each). Representative output:

start-execution-cmk-key-denies-or-disabled-create-nothing:
  expected '...is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> with an explicit deny in a resource-based policy (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)'
  got      '...with an explicit deny in a resource-based policy. (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: 1)'

stop-execution-cmk-error-cause-encrypted-survives-key-disabled-and-denied: same, kms:Decrypt, trailing '.' before the framing.

write-time-cmk-ops-caller-kms-deny-access-denied:
  expected '...kms:DescribeKey on resource: <key-arn> with an explicit deny in an identity-based policy (Service: Kms, ...)'
  got      '...with an explicit deny in an identity-based policy. (Service: Kms, ...)'  — the identity-based variant of the same formatter.

xsvc-sfn-express-cmk-start-sync-execution-key-policy-deny-and-disabled-key: expected and observed are identical apart from the '.' (both carry the normalised '<request-id>'/'<n>'), isolating the period as the whole divergence.

xsvc-sfn-get-execution-history-kms-deny-refuses-even-without-execution-data and xsvc-sfn-kms-access-denied-mid-execution-fails-states-runtime (failure Cause): same, kms:Decrypt, trailing '.'.

In every case the HTTP status, the error code and all variable parts of the message match AWS; role names, session ids, key ids and request ids shown are the run's values filling the template.

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT CMK and create an IAM execution role; grant the role kms:GenerateDataKey, kms:Decrypt and kms:DescribeKey.
2. states:CreateStateMachine (STANDARD, and separately EXPRESS) with EncryptionConfiguration {Type: CUSTOMER_MANAGED_KMS_KEY, KmsKeyId: <the CMK>} and that execution role.
3. PutKeyPolicy on the CMK with the default statement plus Effect Deny, Principal {"AWS": <the calling/execution principal ARN>}, Action ['kms:Encrypt','kms:Decrypt','kms:GenerateDataKey*','kms:ReEncrypt*'], Resource '*'.
4. Call states:StartExecution (STANDARD) / StartSyncExecution (EXPRESS) / StopExecution / GetExecutionHistory, and for the mid-execution case start an execution before the Deny is added and read the failure Cause. Each is refused with the KMS-access-denied code (correct) and nothing is created on the denied StartExecution (correct).
5. Compare the message (or the execution's Cause) to AWS's text. Observed: the KMS sentence ends '...with an explicit deny in a resource-based policy.' followed by ' (Service: Kms, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)'; AWS ends it at '...policy' with no period before the framing.
6. Repeat with the Deny placed in the caller's IAM identity policy on kms:DescribeKey: the same extra '.' appears in the 'identity-based policy' variant.
