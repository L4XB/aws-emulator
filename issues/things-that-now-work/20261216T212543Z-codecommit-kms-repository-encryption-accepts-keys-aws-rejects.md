Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__kms.asymmetric-key-for-repository-encryption-rejected codecommit__kms.create-repository-with-an-asymmetric-encrypt-key-rejected codecommit__kms.create-repository-with-a-mac-key-rejected codecommit__kms.create-repository-with-a-replica-key-from-another-region-rejected codecommit__kms.create-repository-with-a-key-policy-lacking-crypto-actions-rejected codecommit__kms.key-policy-scoped-to-one-repository-id-rekeying-another-repository-rejected codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected codecommit__kms.get-file-by-caller-without-customer-key-grant-denied codecommit__kms.put-file-by-caller-without-customer-key-grant-rejected codecommit__kms.reviewer-without-key-grant-approval-rejected codecommit__kms.identity-policy-denying-kms-blocks-aws-managed-key-repository-denied codecommit__kms.repository-and-its-key-read-from-another-region-rejected
Issue-Key: codecommit__kms.asymmetric-key-for-repository-encryption-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: codecommit__kms.create-repository-with-an-asymmetric-encrypt-key-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Key: codecommit__kms.create-repository-with-a-mac-key-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Key: codecommit__kms.create-repository-with-a-replica-key-from-another-region-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: codecommit__kms.create-repository-with-a-key-policy-lacking-crypto-actions-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Key: codecommit__kms.key-policy-scoped-to-one-repository-id-rekeying-another-repository-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected|_reads_until#25|Timeout|time.sleep(pause)
Issue-Key: codecommit__kms.get-file-by-caller-without-customer-key-grant-denied|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: codecommit__kms.put-file-by-caller-without-customer-key-grant-rejected|_refused#32|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {result!r}")
Issue-Key: codecommit__kms.reviewer-without-key-grant-approval-rejected|_refusal_of#36|AssertionError|raise AssertionError(f"no refusal: the call returned {out!r}")
Issue-Key: codecommit__kms.identity-policy-denying-kms-blocks-aws-managed-key-repository-denied|_read_refusal#24|AssertionError|raise AssertionError(f"GetFile under a KMS deny was served {served['fileSize']} bytes")
Issue-Key: codecommit__kms.repository-and-its-key-read-from-another-region-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.kms#TrentService
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# codecommit__kms: repository encryption accepts keys AWS rejects (asymmetric, HMAC, other-Region), never evaluates key policies or the caller's KMS permissions, and serves repositories across Regions (6 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
SIX net-new root causes behind the twelve failing codecommit__kms checks. A fixer must close ALL SIX before submitting.

=== Cause 1 of 6: an asymmetric KMS key is accepted as a repository's encryption key ===
AWS: Smithy CreateRepository takes kmsKeyId and models EncryptionKeyInvalidUsageException / EncryptionKeyInvalidIdException / EncryptionKeyNotFoundException (client, httpError 400 [defaulted]); CodeCommit's encryption guide states repository encryption takes only symmetric (SYMMETRIC_DEFAULT) keys. Recorded behavior: an RSA_2048 key — even one whose KeyUsage is ENCRYPT_DECRYPT — is refused at CreateRepository and at UpdateRepositoryEncryptionKey with a client 400, and nothing is created or re-keyed; the same call with a symmetric key succeeds and binds that key.
Emulator: CreateRepository returns HTTP 200 and repositoryMetadata.kmsKeyId is the RSA key's ARN.
Why: a repository is reported as encrypted under a key that cannot perform symmetric data-key operations, so the configuration AWS rejects outright deploys here and the failure surfaces only later (or never), and the modeled refusal is unobservable.
Fix: kmsKeyId validation in the codecommit CreateRepository / UpdateRepositoryEncryptionKey handlers — resolve the key through KMS and refuse any KeySpec other than SYMMETRIC_DEFAULT with the modeled client error before recording the repository.
Traces: codecommit__kms.asymmetric-key-for-repository-encryption-rejected, codecommit__kms.create-repository-with-an-asymmetric-encrypt-key-rejected.

=== Cause 2 of 6: an HMAC (GENERATE_VERIFY_MAC) key is accepted as a repository's encryption key ===
AWS: same model/guide as cause 1. Recorded behavior: an HMAC_256 key, whose KeyUsage is not ENCRYPT_DECRYPT, is refused at CreateRepository and creates nothing; the same repository name then succeeds with an ENCRYPT_DECRYPT symmetric key.
Emulator: CreateRepository returns HTTP 200 with the MAC key bound as kmsKeyId.
Why: as cause 1 — an impossible encryption configuration is accepted; it also leaves a repository name consumed that AWS would have left free.
Fix: the same kmsKeyId validation must check KeyUsage == ENCRYPT_DECRYPT, not only existence.
Traces: codecommit__kms.create-repository-with-a-mac-key-rejected.

=== Cause 3 of 6: a key in another Region (a multi-Region replica) is accepted as a repository's encryption key ===
AWS: recorded behavior (CodeCommit encryption guide): a repository's customer managed key must live in the repository's own Region. The replica of a multi-Region key in another Region is refused at CreateRepository with a client 400, while its primary in the repository's Region is accepted.
Emulator: CreateRepository returns HTTP 200 with kmsKeyId 'arn:aws:kms:<other-region>:<account>:key/mrk-<id>' — a key ARN whose Region differs from the repository's.
Why: the repository now depends on a key in a Region CodeCommit cannot call, which AWS prevents at create time; a client validating multi-Region key placement gets the wrong answer.
Fix: the same kmsKeyId validation must compare the key ARN's Region with the repository's Region and refuse a mismatch.
Traces: codecommit__kms.create-repository-with-a-replica-key-from-another-region-rejected.

=== Cause 4 of 6: KMS key policies are not evaluated — a key that grants no cryptographic action, or grants it only for another repository id, is still used ===
AWS: recorded behavior. CodeCommit calls KMS as the service and the KEY POLICY decides:
  - a customer managed key whose policy names the account but allows no cryptographic action (no kms:Encrypt/Decrypt/GenerateDataKey*) refuses CreateRepository with EncryptionKeyAccessDeniedException (modeled, client 400); once the policy allows them the same create succeeds and the repository stores and returns a file under that key;
  - CodeCommit passes the repository id as the KMS encryption context under 'aws:codecommit:id', so a key policy conditioned on kms:EncryptionContext:aws:codecommit:id for ONE repository id refuses to re-key any other repository, and refuses GetFile for a repository whose id is not the one allowed, with EncryptionKeyAccessDeniedException — until that id is added.
Emulator: every one of these calls is served. CreateRepository under the no-crypto-actions policy returned 200; UpdateRepositoryEncryptionKey re-keyed a repository whose id the key policy does not allow (returning repositoryId/kmsKeyId/originalKmsKeyId with 200); and the GetFile-under-a-foreign-encryption-context check never reached a verdict within its 60-second budget, consistent with the emulator never producing the refusal the check polls for.
Why: key-policy scoping — the primary control over who may use a CMK, and the one customers audit — has no effect, so a policy that would lock CodeCommit out in AWS looks fine here, and EncryptionKeyAccessDeniedException is unreachable.
Fix: the KMS call path of the codecommit service (CreateRepository, UpdateRepositoryEncryptionKey and every data-plane read/write) must actually invoke KMS with the repository id as encryption context and surface a KMS denial as EncryptionKeyAccessDeniedException; the KMS service must evaluate the key policy, including kms:EncryptionContext:* conditions.
Traces: codecommit__kms.create-repository-with-a-key-policy-lacking-crypto-actions-rejected, codecommit__kms.key-policy-scoped-to-one-repository-id-rekeying-another-repository-rejected, codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected (timed out; no verdict).

=== Cause 5 of 6: the CALLER's KMS permissions are not required for CodeCommit data operations ===
AWS: recorded behavior (CodeCommit encryption guide). For a repository under a customer managed key, the caller needs KMS permissions on that key in addition to its CodeCommit grant: a principal allowed GetFile/PutFile/UpdatePullRequestApprovalState but nothing in KMS is refused with EncryptionKeyAccessDeniedException on a CMK-encrypted repository (and the write leaves the branch head unmoved, the approval unrecorded) until its policy allows the key, while the AWS managed aws/codecommit key needs no such grant. Conversely a caller whose own identity policy DENIES kms:* cannot read or create a repository even under the AWS managed key.
Emulator: all four calls are served — GetFile returned the file bytes (and 50 bytes under an explicit kms:* Deny), PutFile returned commitId/blobId/treeId with 200, and UpdatePullRequestApprovalState returned 200 with the approval recorded.
Why: the KMS half of CodeCommit's authorization model does not exist, so a least-privilege policy that omits (or denies) key permissions appears to work and fails only against real AWS; the encrypted-repository access-denied path cannot be tested at all.
Fix: the codecommit data-plane handlers must make the KMS Decrypt/GenerateDataKey call under the CALLER's identity (so an identity-policy deny and a missing key grant both bite) and translate the denial into EncryptionKeyAccessDeniedException before touching repository state.
Traces: codecommit__kms.get-file-by-caller-without-customer-key-grant-denied, codecommit__kms.put-file-by-caller-without-customer-key-grant-rejected, codecommit__kms.reviewer-without-key-grant-approval-rejected, codecommit__kms.identity-policy-denying-kms-blocks-aws-managed-key-repository-denied.

=== Cause 6 of 6: a repository and its key are reachable from another Region's endpoints ===
AWS: recorded behavior (CodeCommit regions guide). A repository and its customer managed key exist only in the Region that created them: in that Region both serve the repository's files, while another Region's endpoints answer RepositoryDoesNotExistException for the repository and NotFoundException for the key.
Emulator: the other Region's codecommit endpoint returned the repository's full metadata (accountId, repositoryId, defaultBranch, clone URLs, Arn whose Region is the ORIGINAL one, kmsKeyId) with HTTP 200.
Why: regional isolation — the invariant behind every multi-Region deployment and failover test — does not hold, so a client that targets the wrong Region is silently served instead of being told the repository does not exist there, and the returned ARN contradicts the endpoint it came from.
Fix: Region scoping in the codecommit service's repository state/lookup path — resolve repositories within the request's Region only and answer RepositoryDoesNotExistException elsewhere (the KMS half must likewise answer NotFoundException).
Traces: codecommit__kms.repository-and-its-key-read-from-another-region-rejected.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit__kms 5/17, 12 failed; bootstrap_signal false). Every check creates its own KMS keys/IAM principals and runs a positive control.

- Cause 1: codecommit__kms.asymmetric-key-for-repository-encryption-rejected — 'expected the call to be refused, but it succeeded: {repositoryMetadata:{..., kmsKeyId: arn:aws:kms:us-west-2:<account>:key/<uuid>}, HTTPStatusCode: 200}' for an RSA_2048/ENCRYPT_DECRYPT key; codecommit__kms.create-repository-with-an-asymmetric-encrypt-key-rejected — same, 'the call was expected to be refused but succeeded' with the RSA key bound.
- Cause 2: codecommit__kms.create-repository-with-a-mac-key-rejected — 'the call was expected to be refused but succeeded' with an HMAC_256/GENERATE_VERIFY_MAC key bound as kmsKeyId.
- Cause 3: codecommit__kms.create-repository-with-a-replica-key-from-another-region-rejected — succeeded with kmsKeyId 'arn:aws:kms:us-east-1:<account>:key/mrk-<id>' on a us-west-2 repository.
- Cause 4: codecommit__kms.create-repository-with-a-key-policy-lacking-crypto-actions-rejected — 'the call was expected to be refused but succeeded' (HTTP 200, key bound); codecommit__kms.key-policy-scoped-to-one-repository-id-rekeying-another-repository-rejected — 'expected the call to be refused, but it succeeded: {repositoryId, kmsKeyId, originalKmsKeyId, HTTPStatusCode: 200}'; codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected — 'Check timed out after 60.0s' (the check polls for EncryptionKeyAccessDeniedException after the key policy is narrowed to another repository id).
- Cause 5: codecommit__kms.get-file-by-caller-without-customer-key-grant-denied — 'the call was expected to be refused but returned {commitId, blobId, filePath, fileMode: NORMAL, fileSize: 55, fileContent: b"...", HTTPStatusCode: 200}'; codecommit__kms.identity-policy-denying-kms-blocks-aws-managed-key-repository-denied — 'GetFile under a KMS deny was served 50 bytes'; codecommit__kms.put-file-by-caller-without-customer-key-grant-rejected — 'expected a refusal, the call succeeded with {commitId, blobId, treeId, HTTPStatusCode: 200}'; codecommit__kms.reviewer-without-key-grant-approval-rejected — 'no refusal: the call returned {HTTPStatusCode: 200}'.
- Cause 6: codecommit__kms.repository-and-its-key-read-from-another-region-rejected — 'expected the call to be refused, but it succeeded: {repositoryMetadata:{accountId, repositoryId, repositoryName, defaultBranch: main, cloneUrlHttp, cloneUrlSsh, Arn: arn:aws:codecommit:us-west-2:<account>:<repo>, kmsKeyId: arn:aws:kms:us-west-2:...}, HTTPStatusCode: 200}' when called against the other Region's endpoint.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — CreateRepository/UpdateRepositoryEncryptionKey/GetFile/PutFile all model EncryptionKeyAccessDeniedException, EncryptionKeyDisabledException, EncryptionKeyNotFoundException and EncryptionKeyUnavailableException (client, httpError 400 [defaulted]), plus EncryptionKeyInvalidIdException/EncryptionKeyInvalidUsageException on the key-binding operations; the model does not state which KeySpec/KeyUsage values are acceptable — that is recorded behavior plus CodeCommit's encryption guide.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: kms.create_key(KeySpec='RSA_2048', KeyUsage='ENCRYPT_DECRYPT'), then codecommit.create_repository(kmsKeyId=<that arn>) and update_repository_encryption_key on an existing repository — expect a client 400 both times; observe 200 with the key bound.
3. Cause 2: kms.create_key(KeySpec='HMAC_256', KeyUsage='GENERATE_VERIFY_MAC'), then create_repository(kmsKeyId=<that arn>) — expect a client 400; observe 200.
4. Cause 3: create a multi-Region key, replicate it into another Region, then create_repository(kmsKeyId=<replica arn>) in this Region — expect a client 400; observe 200.
5. Cause 4: create a key whose policy names the account but allows no cryptographic action, then create_repository under it — expect EncryptionKeyAccessDeniedException. Then create a key whose policy allows use only under Condition kms:EncryptionContext:aws:codecommit:id == <repository A id>, and call update_repository_encryption_key for repository B and get_file on a repository whose id is not allowed — expect EncryptionKeyAccessDeniedException for both.
6. Cause 5: create a CMK-encrypted repository with a file; create a principal granted codecommit:GetFile/PutFile/UpdatePullRequestApprovalState and nothing in KMS; call get_file, put_file and update_pull_request_approval_state as that principal — expect EncryptionKeyAccessDeniedException and no state change. Repeat get_file for an aws/codecommit-encrypted repository with a principal whose policy carries {"Effect":"Deny","Action":"kms:*","Resource":"*"} — expect a refusal; observe the bytes.
7. Cause 6: create a repository in Region R, then call get_repository against Region R' (R' != R) — expect RepositoryDoesNotExistException (and NotFoundException from KMS for the key); observe full metadata with HTTP 200.
8. Re-replay the 12 check ids in trace_ids; all must pass.
