Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__kms.create-domain-naming-a-key-that-does-not-exist-rejected codeartifact__kms.create-domain-with-a-key-pending-deletion-rejected-until-cancelled codeartifact__kms.create-domain-with-disabled-key-rejected codeartifact__kms.create-domain-with-disabled-key-rejected-until-enabled codeartifact__kms.create-domain-with-key-awaiting-imported-material-rejected-until-imported codeartifact__kms.create-domain-with-an-hmac-key-rejected codeartifact__kms.create-domain-with-asymmetric-key-rejected codeartifact__kms.create-domain-denied-by-key-policy-until-grant-allowed codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected codeartifact__kms.customer-key-domain-reports-key-arn-and-holds-a-domain-scoped-grant codeartifact__kms.customer-key-domain-grant-is-scoped-to-the-domain-and-retired-on-delete codeartifact__kms.create-repository-in-deleted-customer-key-domain-rejected codeartifact__kms.delete-customer-key-domain-holding-a-repository-rejected codeartifact__kms.each-domain-seals-all-its-repositories-under-its-one-key
Issue-Key: codeartifact__kms.create-domain-naming-a-key-that-does-not-exist-rejected|_answer#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: codeartifact__kms.create-domain-with-a-key-pending-deletion-rejected-until-cancelled|_answer#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: codeartifact__kms.create-domain-with-disabled-key-rejected|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codeartifact__kms.create-domain-with-disabled-key-rejected-until-enabled|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codeartifact__kms.create-domain-with-key-awaiting-imported-material-rejected-until-imported|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: codeartifact__kms.create-domain-with-an-hmac-key-rejected|_refused#10|AssertionError|raise AssertionError(f"the call was expected to be refused and returned {answer!r}")
Issue-Key: codeartifact__kms.create-domain-with-asymmetric-key-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codeartifact__kms.create-domain-denied-by-key-policy-until-grant-allowed|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected|_refused#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: codeartifact__kms.customer-key-domain-reports-key-arn-and-holds-a-domain-scoped-grant|_poll#19|Timeout|time.sleep(2)
Issue-Key: codeartifact__kms.customer-key-domain-grant-is-scoped-to-the-domain-and-retired-on-delete|_poll#13|Timeout|time.sleep(2)
Issue-Key: codeartifact__kms.create-repository-in-deleted-customer-key-domain-rejected|_wait_for#20|Timeout|time.sleep(interval_s)
Issue-Key: codeartifact__kms.delete-customer-key-domain-holding-a-repository-rejected|_wait_for#18|Timeout|time.sleep(2)
Issue-Key: codeartifact__kms.each-domain-seals-all-its-repositories-under-its-one-key|_settled_grants#13|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.kms#TrentService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# codeartifact__kms: 6 net-new causes — CreateDomain never validates the customer encryption key with KMS (missing, pending-deletion, disabled, pending-import, HMAC, asymmetric and policy-denied keys are all accepted) and no domain-scoped KMS grant is ever created or retired

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Behavioral replay of simparity-behavioral-aws-v1 leaves codeartifact__kms at 2/16 (12%) — 14 failing checks, none owned by an open issue. Every one of them turns on the same missing integration: CodeArtifact's CreateDomain never talks to KMS about the encryptionKey it is given. The causes below are separated by the distinct refusal each key class must produce, plus the missing grant lifecycle. THIS ISSUE HAS 6 CAUSES; all six must be closed before submitting.

Cause 1 of 6: a well-formed key ARN in the caller's account and Region that names no key is accepted.
AWS: Smithy CreateDomain (POST /v1/domain, success 200) takes encryptionKey -> Arn (length 1-1011, pattern ^\S+$) and models ValidationException (400) and AccessDeniedException (403). Recorded behavior: CreateDomain resolves the key through KMS first; an ARN that DescribeKey answers NotFoundException for is refused 400 ValidationException with 'KMS key not found: <the encryptionKey ARN from the request>' (fixed text 'KMS key not found: '), no domain is created, and DescribeDomain afterwards answers ResourceNotFoundException "Domain not found. Domain '<domain>' owned by account '<account>' does not exist.".
Emulator: 200 with a domain in status Active whose encryptionKey echoes the nonexistent key, repositoryCount 0.
Why: a typo'd or cross-account key id silently produces a 'working' domain whose assets are claimed to be sealed under a key that does not exist; the client never learns that the encryption it asked for is not in place.
Fix: a KMS resolution step in the CreateDomain handler's validation, ahead of any state write.
Traces: codeartifact__kms.create-domain-naming-a-key-that-does-not-exist-rejected.

Cause 2 of 6: a key whose state makes it unusable (PendingDeletion, Disabled, PendingImport) is accepted.
AWS: recorded behavior — CodeArtifact must create a grant on the key, which fails while the key is not Enabled; CreateDomain is refused 400 ValidationException with the fixed sentence 'KMS key is invalid or lacks permission to create grants.', no domain is created (DescribeDomain -> ResourceNotFoundException with the sentence above) and the key holds no grant. Once the key is usable again (CancelKeyDeletion + EnableKey, EnableKey, or ImportKeyMaterial) the identical call succeeds and reports the key's ARN.
Emulator: all three states return 200 with an Active domain.
Why: the whole point of a customer-managed key is that the customer can disable or schedule it for deletion to stop access; an emulator that keeps creating domains under such keys models the opposite of the security control, and a client testing its key-rotation runbook sees no refusal where AWS gives one.
Fix: the key-state check in the CreateDomain handler's KMS resolution (KeyState must be Enabled before the grant is attempted).
Traces: codeartifact__kms.create-domain-with-a-key-pending-deletion-rejected-until-cancelled, codeartifact__kms.create-domain-with-disabled-key-rejected, codeartifact__kms.create-domain-with-disabled-key-rejected-until-enabled, codeartifact__kms.create-domain-with-key-awaiting-imported-material-rejected-until-imported.

Cause 3 of 6: a key that is not a symmetric encryption key (HMAC_256/GENERATE_VERIFY_MAC, RSA_2048/ENCRYPT_DECRYPT) is accepted.
AWS: recorded behavior — CreateDomain is refused 400 ValidationException with the fixed sentence 'KMS key type not supported. The key must be symmetric' (no trailing period), no domain is created, and the refused key holds no grant; the same domain name with a SYMMETRIC_DEFAULT/ENCRYPT_DECRYPT key is created and that key then holds the domain's one grant.
Emulator: both key specs return 200 with an Active domain keyed to them.
Whey/Why: CodeArtifact encrypts assets with GenerateDataKey/Decrypt, which an HMAC or asymmetric key cannot serve; accepting one produces a domain whose data plane could never work on AWS, so a client validating its key choice gets a false pass.
Fix: the KeySpec/KeyUsage check in the CreateDomain handler's KMS resolution.
Traces: codeartifact__kms.create-domain-with-an-hmac-key-rejected, codeartifact__kms.create-domain-with-asymmetric-key-rejected.

Cause 4 of 6: a key policy denying kms:CreateGrant to the CodeArtifact service principal does not stop CreateDomain.
AWS: recorded behavior — with a key policy statement denying kms:CreateGrant when the request comes through CodeArtifact, CreateDomain is refused 400 ValidationException with the fixed sentence 'KMS key does not have permission to create a grant.', no domain exists, and ListGrants on the key reports none; with the original policy restored the identical call succeeds and the key then holds exactly one grant.
Emulator: 200 with an Active domain; the key policy is never consulted and no grant is attempted.
Why: the key policy is the account's last line of control over which services may wrap data under its key. A client that uses it to fence CodeArtifact out of a key sees the fence silently ignored.
Fix: the grant creation in the CreateDomain handler must actually call KMS CreateGrant and map its refusal to this ValidationException.
Traces: codeartifact__kms.create-domain-denied-by-key-policy-until-grant-allowed.

Cause 5 of 6: a key policy denying kms:DescribeKey through CodeArtifact does not stop CreateDomain, and the relayed KMS refusal is never produced.
AWS: recorded behavior — CodeArtifact reads the key's details on the caller's behalf, so a key policy denying kms:DescribeKey for requests made via CodeArtifact fails CreateDomain with 403 AccessDeniedException whose message is KMS's own, relayed verbatim: it begins 'User: <caller arn> is not authorized to perform: kms:DescribeKey on resource: <key arn> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ' and ends '; Proxy: null)'. Fixed text is everything but the caller ARN, the key ARN and the request id (the request id is a per-run value). No domain and no grant are left behind, and the call succeeds once the statement is removed. The caller's own direct DescribeKey still answers, because it is not routed through CodeArtifact.
Emulator: 200 with an Active domain; DescribeKey is never called through the service principal, so this refusal cannot occur.
Why: clients fence services out of key metadata with exactly this statement and expect a 403 naming kms:DescribeKey; here the domain is created anyway, and the AccessDeniedException class is never exercised on CreateDomain.
Fix: the CreateDomain handler's KMS resolution must perform DescribeKey as the CodeArtifact service principal and relay a KMS AccessDenied as AccessDeniedException with the message above.
Traces: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected.

Cause 6 of 6: a customer-key domain holds no KMS grant — none is created on CreateDomain and none is retired on DeleteDomain.
AWS: recorded behavior — a domain created with a customer-managed key causes CodeArtifact to hold exactly ONE grant on that key: GranteePrincipal and RetiringPrincipal are the regional service principal 'codeartifact.<region>.amazonaws.com', Operations are exactly {Decrypt, Encrypt, GenerateDataKey, ReEncryptTo, RetireGrant}, and the grant's Constraints.EncryptionContextSubset carries 'aws:codeartifact:domain' = the domain's ARN, so the grant is scoped to that one domain. ListGrants on the key shows the grant while the domain lives and shows it retired (gone) after the domain is deleted; re-creating the domain creates a fresh grant.
Emulator: ListGrants on the key is empty for the whole life of the domain, so every check that waits for the grant to appear (or to be retired) runs out its budget — these five checks time out at 60s on that poll, and nothing later in them is exercised.
Why: the grant is the observable record that CodeArtifact may use the key, and that it stops being able to when the domain goes. A client auditing its keys (ListGrants, or a CloudTrail/grant-based review) sees no grant where AWS shows one, cannot verify the encryption-context scoping that confines CodeArtifact to one domain, and cannot verify that deleting a domain revokes that access.
Fix: the KMS grant lifecycle belongs in the CreateDomain handler (CreateGrant with the grantee/retiring principal, operation set and EncryptionContextSubset above) and in the DeleteDomain handler (retire that grant), with the grant stored in KMS state so ListGrants reports it.
Traces: codeartifact__kms.customer-key-domain-reports-key-arn-and-holds-a-domain-scoped-grant, codeartifact__kms.customer-key-domain-grant-is-scoped-to-the-domain-and-retired-on-delete, codeartifact__kms.create-repository-in-deleted-customer-key-domain-rejected, codeartifact__kms.delete-customer-key-domain-holding-a-repository-rejected, codeartifact__kms.each-domain-seals-all-its-repositories-under-its-one-key.

## Evidence
Suite: simparity-behavioral-aws-v1; codeartifact__kms 2/16 (12%), 14 failed — all clustered here.

Cause 1 — create-domain-naming-a-key-that-does-not-exist-rejected: the call was expected to be refused but returned {'domain': {'name': 'sim2real-xsvc-nokey-f46066a9bb6d', 'status': 'Active', 'encryptionKey': 'arn:aws:kms:us-west-2:000000000000:key/49237235-6efc-526d-81b0-747ef643b3e7', ...}} (HTTP 200); expected ('ValidationException', 'KMS key not found: <absent key arn>'). The check first proves the ARN names no key: DescribeKey on it answers ('NotFoundException', "Key '<arn>' does not exist").

Cause 2 — create-domain-with-a-key-pending-deletion-rejected-until-cancelled, create-domain-with-disabled-key-rejected, create-domain-with-disabled-key-rejected-until-enabled, create-domain-with-key-awaiting-imported-material-rejected-until-imported: each returned HTTP 200 with an Active domain (e.g. 'sim2real-xsvc-pend-042a5e568ac2', 'sim2real-xsvc-5a6324b0a332', 'sim2real-xsvc-off-6f1d0d1c5ed3', 'sim2real-xsvc-byok-52c561cd55d8'); expected ('ValidationException', 'KMS key is invalid or lacks permission to create grants.').

Cause 3 — create-domain-with-an-hmac-key-rejected (key created HMAC_256/GENERATE_VERIFY_MAC) returned 200 Active domain 'ca-hmac-2dff0ab5efd2'; create-domain-with-asymmetric-key-rejected (RSA_2048) returned 200 Active domain 'sim2real-xsvc-asym-e0a3797cfed0'; both expected ('ValidationException', 'KMS key type not supported. The key must be symmetric').

Cause 4 — create-domain-denied-by-key-policy-until-grant-allowed: after PutKeyPolicy adding the CreateGrant deny (readback confirms the statement is stored), CreateDomain succeeded: {'name': 'sim2real-xsvc-deny-223d9b26b323', 'status': 'Active', 'encryptionKey': 'arn:aws:kms:us-west-2:000000000000:key/fbdec858-...'}; expected ('ValidationException', 'KMS key does not have permission to create a grant.') with zero grants on the key.

Cause 5 — create-domain-with-describe-key-denied-through-codeartifact-rejected: after PutKeyPolicy adding 'RefuseKeyDetailsToCodeArtifact' (readback confirms the Sid, and the caller's own DescribeKey still answers Enabled), CreateDomain returned {'name': 'sim2real-xsvc-dk-b879fd67aada', 'status': 'Active', ...}; expected AccessDeniedException whose message starts 'User: <caller arn> is not authorized to perform: kms:DescribeKey on resource: <key arn> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ' and ends '; Proxy: null)'.

Cause 6 — customer-key-domain-reports-key-arn-and-holds-a-domain-scoped-grant, customer-key-domain-grant-is-scoped-to-the-domain-and-retired-on-delete, create-repository-in-deleted-customer-key-domain-rejected, delete-customer-key-domain-holding-a-repository-rejected, each-domain-seals-all-its-repositories-under-its-one-key: all five report 'Check timed out after 60.0s'. Each is blocked on a ListGrants poll for the domain's grant — _wait_for(lambda: _service_grants(kms, key_id, 'codeartifact.<region>.amazonaws.com'), len == 1, 'one CodeArtifact grant on the domain key') / _poll(_grants_for(kms, key_id, domain_arn) filtered on Constraints.EncryptionContextSubset['aws:codeartifact:domain'] == domain ARN, 'a grant naming the domain') — which never becomes non-empty, so the timeout is the absent grant, not a slow emulator. CreateDomain/DescribeDomain themselves answer and report the key ARN, so only the grant is missing.

All key ids, key ARNs, domain names and request ids above are per-run values; the requirements are the status codes, error codes, the fixed text of each message, and the grant's principal/operations/encryption-context shape.

## Steps to Reproduce
Boot the emulator from this checkout and replay the 14 checks in trace_ids. By hand, with kms and codeartifact clients pointed at the emulator (all keys in the caller's account and Region):

Cause 1: k = create_key(); absent = <k.Arn with its key id replaced by an unused UUID>; describe_key(KeyId=absent) -> NotFoundException; create_domain(domain=D, encryptionKey=absent) -> expect 400 ValidationException 'KMS key not found: <absent>' and describe_domain(domain=D) -> ResourceNotFoundException "Domain not found. Domain 'D' owned by account '<account>' does not exist."; observe 200 Active.

Cause 2: for each of (a) create_key + schedule_key_deletion, (b) create_key + disable_key, (c) create_key(Origin='EXTERNAL') left awaiting material, confirm the KeyState via describe_key, then create_domain(domain=D, encryptionKey=<key arn>) -> expect 400 ValidationException 'KMS key is invalid or lacks permission to create grants.' and no domain; then restore the key (cancel_key_deletion+enable_key / enable_key / import_key_material) and the identical call must succeed and report the key ARN.

Cause 3: create_key(KeySpec='HMAC_256', KeyUsage='GENERATE_VERIFY_MAC') and create_key(KeySpec='RSA_2048', KeyUsage='ENCRYPT_DECRYPT'); create_domain with each -> expect 400 ValidationException 'KMS key type not supported. The key must be symmetric', no domain and no grant on the key; then the same domain name with a SYMMETRIC_DEFAULT key must be created and that key must hold one grant.

Cause 4: create_key(); put_key_policy adding a Deny of kms:CreateGrant conditioned on the request coming via CodeArtifact; create_domain(domain=D, encryptionKey=<arn>) -> expect 400 ValidationException 'KMS key does not have permission to create a grant.', describe_domain -> ResourceNotFoundException, list_grants(KeyId) -> none; restore the original policy and the same call must succeed with exactly one grant on the key.

Cause 5: create_key(); put_key_policy adding a Deny of kms:DescribeKey conditioned on CodeArtifact; the caller's own describe_key still answers; create_domain(domain=D, encryptionKey=<arn>) -> expect 403 AccessDeniedException with the relayed KMS message naming kms:DescribeKey and the key ARN; restore the policy and the create must succeed.

Cause 6: create_key(); create_domain(domain=D, encryptionKey=<key id>) -> the response must report the key's ARN; then list_grants(KeyId=<key id>) -> expect exactly one grant with GranteePrincipal and RetiringPrincipal 'codeartifact.<region>.amazonaws.com', Operations {Decrypt, Encrypt, GenerateDataKey, ReEncryptTo, RetireGrant} and Constraints.EncryptionContextSubset {'aws:codeartifact:domain': '<domain arn>'}; observe an empty grant list. Create a repository and publish an asset (the asset must round-trip byte-exact), then delete_repository + delete_domain and poll list_grants until the grant is retired; re-creating the domain must create a fresh grant.
