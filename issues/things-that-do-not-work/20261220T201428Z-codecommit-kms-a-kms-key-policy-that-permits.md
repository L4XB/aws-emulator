Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected
Issue-Key: codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected|_reads_until#25|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.kms#TrentService
Issue-Commit: 2c1b67277901e69f5b775918faed9bbd6d02493e

# codecommit__kms: a KMS key policy that permits cryptographic use only under another repository id never blocks GetFile/GetBlob/GetRepository — the reads keep being served and the check never converges

> _Note: this issue was identified against the code base at commit `2c1b67277901e69f5b775918faed9bbd6d02493e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFile

## Description
Cause 1 of 1: CodeCommit reads of a repository encrypted with a customer managed key are never authorized against that key's policy under the repository's encryption context, so narrowing the key policy to a different repository id leaves GetFile, GetBlob and GetRepository answering normally forever. The check polls for the refusal and never sees it, so it hangs to the 60 s harness cap. Failing check: codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected.

AWS: CodeCommit encrypts and decrypts a repository's contents with the repository's KMS key, passing the repository's id to KMS in the encryption context under the key `kms:EncryptionContext:aws:codecommit:id` (https://docs.aws.amazon.com/codecommit/latest/userguide/encryption.html). A key policy whose kms:Decrypt/kms:GenerateDataKey* grant is conditioned `StringEquals { "kms:EncryptionContext:aws:codecommit:id": <some other uuid> }` therefore does not authorize the decrypt for THIS repository, and every read that needs the plaintext is refused. Smithy: GetFile, GetBlob and GetRepository each declare EncryptionKeyAccessDeniedException (errorKind client, httpError 400; shape doc "An encryption key could not be accessed"). Per the recording the refusal is:
  code    = EncryptionKeyAccessDeniedException (HTTP 400)
  message = "AWS CodeCommit is not authorized to access the KMS key <key-arn>"
Fixed text: "AWS CodeCommit is not authorized to access the KMS key "; variable part: the repository's resolved KMS key ARN from state (the arn:aws:kms:<region>:<account>:key/<key-id> of the key the repository was created with — never a literal from one run). Restoring the grant, either unconditioned or conditioned on the repository's OWN repositoryId, must make the identical bytes readable again.

Emulator: with the repository created under the customer key, the initial reads are served correctly (GetFile/GetBlob return the file bytes, GetRepository reports the key ARN). After PutKeyPolicy narrows cryptographic use to a stranger uuid, all three readers keep returning ok with the same values — no EncryptionKeyAccessDeniedException is ever produced. The check's poll loop (2 s, backing off to 20 s, budget 180 s) therefore never reaches its wanted state and the run is killed: "Check timed out after 60.0s". The timeout is the emulator's non-convergence, not a runner defect: against a correct implementation the loop returns on its first round.

Why: a client relying on KMS as the control point for repository data gets a false sense of enforcement — revoking or scoping the CMK's policy appears to take effect (PutKeyPolicy succeeds) while the repository's files remain fully readable. Key-policy-based revocation and encryption-context scoping, the documented way to confine a CodeCommit key to one repository, are silently inert, and no code path ever exercises EncryptionKeyAccessDeniedException, so callers never see the refusal AWS gives them.

Fix: belongs in the codecommit read handlers' decryption/authorization step — GetFile, GetBlob and GetRepository (and any shared repository-read helper in services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/) must call KMS for the repository's key with the encryption context {"aws:codecommit:id": <repositoryId>} and map a KMS authorization failure onto EncryptionKeyAccessDeniedException with the message above, instead of reading stored bytes directly. The KMS side must evaluate a key policy statement's `StringEquals` condition on `kms:EncryptionContext:aws:codecommit:id` when a decrypt/GenerateDataKey request names that context.

Traces: codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected.

## Evidence
Check codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected, [mismatch]:
  Error: Check timed out after 60.0s

The check (GROUP=encryption, SERVICES=[codecommit, kms]) does:
  1. CreateKey with a policy whose CryptoForOneRepository statement is UNCONDITIONED -> reads must be served.
     Emulator: served, as expected ({GetFile: (ok, body), GetBlob: (ok, body), GetRepository: (ok, key_arn)}).
  2. PutKeyPolicy narrowing kms:Encrypt/Decrypt/ReEncrypt*/GenerateDataKey* with
     Condition StringEquals {"kms:EncryptionContext:aws:codecommit:id": <stranger uuid>}
     then polls every reader until all three answer
       ("EncryptionKeyAccessDeniedException", "AWS CodeCommit is not authorized to access the KMS key <key_arn>")
     within a 180 s budget.
     Emulator: the readers never change their answer; they keep returning the served values, so the poll loop
     never satisfies its wanted state and the check is killed at the 60 s cap. No EncryptionKeyAccessDeniedException
     is ever returned by GetFile, GetBlob or GetRepository.
  3. (never reached) restoring the policy with the repository's own repositoryId must serve the bytes again.

Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json):
  GetFile errors include EncryptionKeyAccessDeniedException (client, 400); same for GetBlob and GetRepository.
  EncryptionKeyAccessDeniedException { errorKind: client, httpError: 400, members: { message -> Message } }.

Expected vs actual, after the narrowing PutKeyPolicy:
  expected: GetFile/GetBlob/GetRepository -> 400 EncryptionKeyAccessDeniedException,
            "AWS CodeCommit is not authorized to access the KMS key <repository's key ARN>"
  actual:   GetFile -> 200 with fileContent; GetBlob -> 200 with content; GetRepository -> 200 with kmsKeyId

## Steps to Reproduce
1. Boot the emulator; point codecommit and kms clients at it.
2. kms.CreateKey with a policy containing an Allow of kms:Encrypt/kms:Decrypt/kms:ReEncrypt*/kms:GenerateDataKey* to arn:aws:iam::<account>:root on Resource "*", with NO Condition.
3. codecommit.CreateRepository(repositoryName=<name>, kmsKeyId=<key ARN>); note the returned repositoryId.
4. codecommit.PutFile(repositoryName=<name>, branchName="main", filePath="notes/context.txt", fileContent=<bytes>); note blobId.
5. Confirm GetFile(commitSpecifier="main", filePath=...), GetBlob(blobId=...) and GetRepository all answer.
6. kms.PutKeyPolicy(KeyId=<key ARN>, PolicyName="default", Policy=<same document, but the crypto statement gains Condition StringEquals {"kms:EncryptionContext:aws:codecommit:id": <a random uuid that is no repository's id>}>).
7. Re-call GetFile, GetBlob and GetRepository: they are still served. AWS refuses all three with 400 EncryptionKeyAccessDeniedException, "AWS CodeCommit is not authorized to access the KMS key <key ARN>".
8. PutKeyPolicy again with the condition set to the repository's own repositoryId and confirm the same bytes read back.
9. Re-replay codecommit__kms.get-file-under-a-key-policy-for-another-repository-id-rejected to confirm it now converges instead of timing out.
