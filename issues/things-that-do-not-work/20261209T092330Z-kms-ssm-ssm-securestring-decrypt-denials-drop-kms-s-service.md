Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__ssm.get-parameters-decrypt-without-kms-decrypt-rejected kms__ssm.parameter-history-decrypt-with-one-version-key-withheld-rejected
Issue-Key: kms__ssm.get-parameters-decrypt-without-kms-decrypt-rejected|run#30|AssertionError|assert refused == _DENIED, f"the batch with one withheld key answered {refused!r}"
Issue-Key: kms__ssm.parameter-history-decrypt-with-one-version-key-withheld-rejected|run#31|AssertionError|assert refused == _DENIED, f"the history with version 1's key withheld answered {refused!r}"
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# ssm SecureString decrypt denials drop KMS's service-exception envelope: the relayed AccessDeniedException message omits ' (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)'

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameters

## Description
Cause 1 of 1: when Systems Manager relays a KMS `kms:Decrypt` denial for a SecureString read, it serves KMS's bare authorization sentence and drops the service-exception envelope AWS appends to a relayed error.

AWS: recorded behavior only for the envelope (neither the SSM nor the KMS Smithy model states the text of a relayed message). GetParameters with `WithDecryption=true` decrypts each member under the key it was written with, and GetParameterHistory does the same per version; a caller lacking `kms:Decrypt` on any one of those keys is refused the WHOLE call. The refusal is HTTP 400 with `Error.Code` `AccessDeniedException` and a message that is KMS's own authorization sentence followed by the SDK service-exception envelope KMS's answer carried:
  `User: <callerArn> is not authorized to perform: kms:Decrypt on resource: <keyArn> because no identity-based policy allows the kms:Decrypt action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <requestId>; Proxy: null)`
The fixed text is `User: `, ` is not authorized to perform: kms:Decrypt on resource: `, ` because no identity-based policy allows the kms:Decrypt action`, and then the literal envelope ` (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: `, `; Proxy: null)`. The variable parts are the assumed-role caller ARN, the key ARN whose decrypt was denied, and the request id of the inner KMS call. The refusal is total: no member is returned and none is listed in `InvalidParameters`; granting the withheld key makes the identical call return every member in plaintext.

Emulator: the `Error.Code` (`AccessDeniedException`), the status, the caller ARN, the key ARN and the authorization sentence are all correct — the message simply ENDS at `...allows the kms:Decrypt action`, with no envelope. Both affected checks mask the caller, the key and the request id before comparing, so the only difference they see is the missing envelope clause, not any per-run value:
  got `'User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action'`
  want `'User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: {request_id}; Proxy: null)'`

Why: the envelope is how a client knows the denial came from a DOWNSTREAM service rather than from Systems Manager itself. A caller that greps the message for `Service: AWSKMS` to decide whether to fix a KMS key policy (rather than an SSM permission) never matches, and a caller that extracts the inner `Request ID:` to correlate the refusal with a CloudTrail KMS event has nothing to extract. The parameter-store KMS failure mode becomes indistinguishable from an SSM-side denial.

Fix: the SecureString decrypt path shared by the parameter reads — where the relayed KMS error is turned into this service's `AccessDeniedException`, the inner error's service-exception envelope must be appended to the message (service `AWSKMS`, the inner status code, the inner error code, the inner call's request id, `Proxy: null`). It is one formatting point serving both operations, not two per-operation fixes.

Traces: kms__ssm.get-parameters-decrypt-without-kms-decrypt-rejected (fails at line 153), kms__ssm.parameter-history-decrypt-with-one-version-key-withheld-rejected (fails at line 155). Component: services/service-com-amazonaws-ssm-amazonssm/src/ops/get_parameters.rs and .../get_parameter_history.rs, plus the shared KMS-relay error mapping they call (the same path GetParameter uses).

## Evidence
Both checks mask the per-run values ({caller}, {key}, {request_id}) before comparing, so the diff is the envelope alone.

GetParameters leg — reader role allowed ssm:GetParameters on both parameter ARNs and kms:Decrypt on the GRANTED key only; two SecureString parameters written under two different CMKs.
  call:     ssm:GetParameters(Names=[<granted>, <withheld>], WithDecryption=True)
  expected: ("AccessDeniedException",
    "User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: {request_id}; Proxy: null)")
  actual:   ("AccessDeniedException",
    "User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action")
  Failing assertion (line 153): "the batch with one withheld key answered ('AccessDeniedException', 'User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action')"

GetParameterHistory leg — one SecureString parameter, version 1 under <firstKey> and version 2 under <secondKey>; the reader is granted kms:Decrypt on <secondKey> only.
  call:     ssm:GetParameterHistory(Name=<name>, WithDecryption=True)
  expected / actual: exactly as above (same expected envelope, same truncated actual).
  Failing assertion (line 155): "the history with version 1's key withheld answered ('AccessDeniedException', 'User: {caller} is not authorized to perform: kms:Decrypt on resource: {key} because no identity-based policy allows the kms:Decrypt action')"

Everything around the message is already correct and asserted passing in both checks: the undecrypted reads return both members/versions as ciphertext with the right KeyIds, the single granted member decrypts on its own, and after granting the withheld key the whole batch/history decrypts with InvalidParameters == [].

## Steps to Reproduce
GetParameters leg:
1. kms:CreateKey twice -> <openKeyArn>, <shutKeyArn>.
2. ssm:PutParameter(Name=<base>/granted, Type="SecureString", KeyId=<openKeyArn>) and ssm:PutParameter(Name=<base>/withheld, Type="SecureString", KeyId=<shutKeyArn>).
3. iam:CreateRole assumable by the account root; iam:PutRolePolicy allowing ssm:GetParameters on both parameter ARNs and kms:Decrypt on <openKeyArn> ONLY.
4. sts:AssumeRole and build an SSM client from the session credentials.
5. ssm:GetParameters(Names=[both], WithDecryption=True).
6. Read Error.Message: it ends at "...allows the kms:Decrypt action". AWS appends " (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)".

GetParameterHistory leg:
1. kms:CreateKey twice -> <firstKeyArn>, <secondKeyArn>.
2. ssm:PutParameter(Name=<name>, Type="SecureString", KeyId=<firstKeyArn>), then ssm:PutParameter(same name, Type="SecureString", KeyId=<secondKeyArn>, Overwrite=True) -> Version 2.
3. Role as above but allowing ssm:GetParameterHistory + ssm:GetParameter on the parameter ARN and kms:Decrypt on <secondKeyArn> ONLY; assume it.
4. ssm:GetParameterHistory(Name=<name>, WithDecryption=True): same truncated message.
