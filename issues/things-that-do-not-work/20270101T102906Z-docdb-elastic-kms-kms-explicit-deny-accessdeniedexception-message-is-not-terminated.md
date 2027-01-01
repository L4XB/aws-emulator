Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected
Issue-Key: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected|run#16|AssertionError|assert direct == ("AccessDeniedException", _denial_text(denied, direct[1])), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda com.amazonaws.kms#TrentService
Issue-Commit: fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172

# KMS explicit-deny AccessDeniedException message is not terminated as AWS words it, so a resource-policy denial relayed by DocDB Elastic cannot be matched

> _Note: this issue was identified against the code base at commit `fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGrant

## Description
Cause 1 of 1: KMS's AccessDeniedException for a call blocked by an explicit Deny in the key's resource-based policy ends its sentence without the terminating period AWS emits (and, separately, without the authorization-details trailer AWS appends), so the refusal text does not match AWS's message for that error class. Failing check: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected.

AWS: recorded behavior only — AccessDeniedException is not a modelled error of CreateGrant (Smithy: KMS CreateGrant errors = DependencyTimeoutException, DisabledException, DryRunOperationException, InvalidArnException, InvalidGrantTokenException, KMSInternalException, KMSInvalidStateException, LimitExceededException, NotFoundException), so its message is fixed by recorded behavior. When a key policy carries an explicit Deny on kms:CreateGrant, a direct CreateGrant against that key is refused HTTP 400 with Error Code AccessDeniedException and a message whose template is: `User: <caller-arn> is not authorized to perform: kms:CreateGrant on resource: <key-arn> with an explicit deny in a resource-based policy.` The fixed text is `User: `, ` is not authorized to perform: `, ` on resource: `, ` with an explicit deny in a resource-based policy.` — including the final period that closes the sentence. The variable parts are the caller's principal ARN (from the signing identity), the action name (from the operation being authorized) and the key ARN (from the request/state). AWS then continues the message with its per-request trailer: ` Go to <https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id>> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`, where the authorization id is minted per request; the check derives that trailer from whatever the response carries, so the divergence it proves is the sentence terminator, while the absent trailer is the same gap already open as 20261229T143122Z-iam-kms-kms-accessdeniedexception-messages-omit-the-per-request-authorization.md for the identity-based variant (that issue covers CreateKey/identity-based denials and does not cover this resource-policy explicit-deny path, and it does not carry this check's replay key).

Emulator: the code and status are right, but the message is emitted as `User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:CreateGrant on resource: <key-arn> with an explicit deny in a resource-based policy` — the clause is unterminated, there is no period, and nothing follows it. Equality against AWS's message therefore fails on the last character.

Why: a client that classifies or asserts on the denial text (and any relaying caller that embeds KMS's message verbatim — DocDB Elastic CreateCluster is expected to relay exactly this string, suffixed with `(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <kms-request-id>; Proxy: null)`) sees a message that is not AWS's, so exact-match handling and the relayed-refusal form both break. Because the check stops at this first assertion, the downstream behaviour it also pins — CreateCluster refusing a key whose policy denies kms:CreateGrant, leaving no cluster under the requested name and no grants on the key, and accepting the identical request once the original policy is restored — is never reached and remains unverified behind this message defect.

Fix: the KMS authorization-denial message builder (the component that formats AccessDeniedException for an explicit Deny in a resource-based policy) — terminate the clause with a period and append the authorization-details pointer and authorization id; and the docdb-elastic CreateCluster handler's relay of that KMS refusal, which must carry the message through unchanged.

Traces: docdb-elastic__kms.create-cluster-key-policy-denying-create-grant-rejected.

## Evidence
AssertionError from check_docdb_elastic__kms_create_cluster_key_policy_denying_create_grant_rejected.py line 207: "a direct CreateGrant should meet the explicit deny with its authorization id, got ('AccessDeniedException', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kms:CreateGrant on resource: arn:aws:kms:us-west-2:000000000000:key/33b33bfa-c43e-4b5b-a342-c786bd56734c with an explicit deny in a resource-based policy')".

Expected (AWS): Error Code AccessDeniedException, HTTP 400, message `User: <caller-arn> is not authorized to perform: kms:CreateGrant on resource: <key-arn> with an explicit deny in a resource-based policy.` followed by ` Go to <console authorization-details URL> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`.
Actual (emulator): same code and status, message identical up to and including `...in a resource-based policy` but with no terminating period and no trailer. The account id, user name, region and key UUID above are this run's values filling the template, not requirements.

## Steps to Reproduce
1. CreateKey (customer managed, symmetric).
2. PutKeyPolicy on that key with a policy that Allows kms:* to the account root and explicitly Denies kms:CreateGrant to the account root.
3. Call CreateGrant on that key ARN (e.g. GranteePrincipal docdb-elastic.<region>.amazonaws.com, Operations=[Decrypt]) until it is refused.
4. Read Error.Code and Error.Message: the code is AccessDeniedException but the message ends at `...with an explicit deny in a resource-based policy` with no terminating period and no `Go to .../authorization-details/<id> ... authorization id: <id>` trailer.
5. (Blocked behind step 4) CreateCluster on docdb-elastic with kmsKeyId set to that key and observe whether the refusal relays KMS's message verbatim with the `(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)` suffix, leaves no cluster of that name and no grants on the key, and whether the identical request is accepted once the original key policy is restored.
