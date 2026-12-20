Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__iam__kms__sts.cmk-table-read-denied-without-decrypt-until-key-grant
Issue-Key: dynamodb__iam__kms__sts.cmk-table-read-denied-without-decrypt-until-key-grant|_refused#26|AssertionError|raise AssertionError(f"expected the read to be refused, but it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# dynamodb GetItem on a CMK-encrypted table is served to a principal with no kms:Decrypt grant on the key

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetItem

## Description
Cause 1 of 1 — reads of a table encrypted with a customer managed KMS key do not require kms:Decrypt on that key.
AWS: a table whose SSESpecification names a customer managed CMK is decrypted on each read with that key, so the caller's permissions must cover kms:Decrypt on the key (via its key policy or a grant) in addition to dynamodb:GetItem. Without it the read is refused — DynamoDB surfaces the KMS denial (AccessDeniedException whose message names the key and the kms:Decrypt the caller lacks) and returns no item; once the key grant (or key-policy statement) is added the identical read returns the item. Recorded behavior only (the KMS dependency is not expressed in the DynamoDB Smithy model).
Emulator: the read answers HTTP 200 with the item ({'Item': {'total': {'N': '42'}, 'pk': {'S': 'invoice-3'}}}) although the caller has no kms:Decrypt on the CMK.
Why: the encryption-key boundary is invisible: a client cannot verify that revoking a key grant locks a table, and a principal that was deliberately cut off from the key still reads plaintext items.
Fix: the dynamodb read path for CMK-encrypted tables — call/authorize KMS Decrypt with the caller's context (and surface the KMS denial as AccessDeniedException) instead of serving the item unconditionally.
Traces: dynamodb__iam__kms__sts.cmk-table-read-denied-without-decrypt-until-key-grant

## Evidence
AssertionError: expected the read to be refused, but it answered {'Item': {'total': {'N': '42'}, 'pk': {'S': 'invoice-3'}}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} — the role held dynamodb:GetItem but no kms:Decrypt on the table's customer managed key.

## Steps to Reproduce
1. Create a KMS CMK whose key policy does not grant the test role kms:Decrypt. 2. Create a DynamoDB table with SSESpecification {Enabled: true, SSEType: KMS, KMSMasterKeyId: <cmk>} and put an item. 3. Create a role allowed dynamodb:GetItem on the table but nothing on the key, AssumeRole, and call GetItem — observe the item instead of a refusal. 4. Add a kms:Decrypt grant and observe the same success, so the two states are indistinguishable.
