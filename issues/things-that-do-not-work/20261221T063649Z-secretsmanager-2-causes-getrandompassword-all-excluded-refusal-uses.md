Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-get-random-password-refusal-precedence-and-punctuation-set
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-get-random-password-refusal-precedence-and-punctuation-set secretsmanager-random-password-space-only-pool-refused secretsmanager-update-secret-metadata-only-mints-no-version
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|GetRandomPassword|4xx->4xx|$.Message
Issue-Key: secretsmanager|GetRandomPassword|4xx->4xx|$.__type
Issue-Key: secretsmanager|ListSecretVersionIds|2xx->2xx|$.Versions[*]
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 6a8c49ef5208103ae53151b7c1cb4409b11b42a9

# secretsmanager: 2 causes — GetRandomPassword all-excluded refusal uses the wrong error class, and ListSecretVersionIds reports the default KMS key as an alias

> _Note: this issue was identified against the code base at commit `6a8c49ef5208103ae53151b7c1cb4409b11b42a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRandomPassword

## Description
2 net-new root causes in the secretsmanager emulator, found by replaying the wire fixture corpus (simparity-wire-aws-v1). Neither divergence cluster carried a stub_path or an owned_by, so neither is already filed. The open issue 20261220T223450Z-secretsmanager-getrandompassword-with-every-character-class-excluded-is.md describes the same GetRandomPassword guard from the BEHAVIORAL corpus but carries no wire replay key, so the wire steps below are not gated by it; the open issue 20261217T030607Z-secretsmanager-input-validation-modeled-refusals-replaced-by-generic.md covers SecretId/Name/RotationRules/PolicyName validation on other operations and names neither of these causes.

Cause 1 of 2: GetRandomPassword with the whole alphabet excluded is refused with the wrong error code and an emulator-authored message.
AWS: Smithy (com.amazonaws.secretsmanager#secretsmanager, GetRandomPassword) models exactly three errors — InternalServiceError (server, 500), InvalidParameterException (client, 400) and InvalidRequestException (client, 400) — over input members PasswordLength (long, @range 1..4096), ExcludeCharacters (@length 0..4096) and the boolean flags ExcludeNumbers / ExcludePunctuation / ExcludeUppercase / ExcludeLowercase / IncludeSpace / RequireEachIncludedType. When the Exclude* flags leave no legal alphabet (ExcludeUppercase, ExcludeLowercase, ExcludeNumbers and ExcludePunctuation all true with IncludeSpace at its default false, or a pool reduced to the space character only), the request is invalid as a whole rather than carrying one illegal parameter value, and AWS refuses it with HTTP 400, error code InvalidRequestException and the message "All characters have been excluded from selection." (the code/message pairing is recorded behavior only — the model declares both candidate client errors but not which applies; the recorded response states the refusal). That message is 100% fixed text: it interpolates no member name, no request value and no limit, so there is nothing in it to substitute per request.
Emulator: it answers HTTP 400 with __type "InvalidParameterException" and Message "All characters of the desired type have been excluded." — a different modeled error class and a sentence AWS does not use. The same wrong pair comes back whether RequireEachIncludedType is set or not and whether the pool is emptied by the four Exclude* flags or reduced to space-only, so a single empty-alphabet guard is behind all three affected steps.
Why: a client catching the modeled InvalidRequestException (SecretsManager.Client.exceptions.InvalidRequestException) does not catch this refusal at all and sees an unrelated InvalidParameterException escape; a client that branches on, logs or diffs the refusal text never matches AWS's sentence. Password-generation wrappers that treat InvalidParameterException as "one bad knob, retry without it" and InvalidRequestException as "the constraint set is contradictory, ask the operator" take the wrong recovery branch.
Fix: the empty-alphabet/constraint validation in the GetRandomPassword handler of the secretsmanager service crate — it must raise the service's InvalidRequestException carrying AWS's fixed sentence instead of InvalidParameterException with a locally worded one. Every other GetRandomPassword assertion in the corpus (length, per-class exclusion, IncludeSpace, ExcludeCharacters, the 32-character default) passed and must keep passing.
Traces: secretsmanager-get-random-password-refusal-precedence-and-punctuation-set#task#2, secretsmanager-get-random-password-refusal-precedence-and-punctuation-set#task#4, secretsmanager-random-password-space-only-pool-refused#task#1.

Cause 2 of 2: ListSecretVersionIds reports a default-encrypted version's KmsKeyIds as the KMS alias instead of AWS's DefaultEncryptionKey token.
AWS: Smithy models ListSecretVersionIds output member Versions as SecretVersionsListType of SecretVersionsListEntry, whose member KmsKeyIds is documented as "The KMS keys used to encrypt the secret version." The model does not state the token used for a secret that was created with no KmsKeyId; recorded behavior only: for a version encrypted with the account's AWS-managed Secrets Manager key, AWS reports KmsKeyIds as the single-element list ["DefaultEncryptionKey"] — a fixed sentinel token, not a key id, key ARN or alias. (The same version's VersionId and VersionStages are reported normally, and CreatedDate is a per-run timestamp that is not a requirement.)
Emulator: for the same default-encrypted version it reports KmsKeyIds as ["alias/aws/secretsmanager"], i.e. it echoes the alias of the AWS-managed key instead of the sentinel. Status is 200 and every other member of the entry matches, so only the KmsKeyIds projection diverges.
Why: a client that distinguishes default-encrypted versions from customer-managed-key versions by testing KmsKeyIds for the DefaultEncryptionKey sentinel concludes the version is encrypted under an explicit customer key; compliance and key-inventory tooling that collects KmsKeyIds across versions records a key alias that the secret's own KmsKeyId never names, and code that resolves each reported entry as a real KMS key id issues lookups for a value AWS never returns here.
Fix: the KmsKeyIds projection for versions in the ListSecretVersionIds handler/serializer of the secretsmanager service crate (the per-version read model) — a version encrypted with the service default must project the fixed DefaultEncryptionKey token, while a version encrypted with an explicitly supplied KmsKeyId keeps projecting that key.
Traces: secretsmanager-update-secret-metadata-only-mints-no-version#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 1054 steps, 1008 passed, 46 mismatched, 25 divergence clusters, score 95.6%. The two clusters below carried an empty stub_path and an empty owned_by.

Cause 1 — divergence cluster service=secretsmanager|GetRandomPassword|status=400->400|keys=$.Message,$.__type (3 affected steps):
  fixture secretsmanager-get-random-password-refusal-precedence-and-punctuation-set, step task#2 (representative)
  also secretsmanager-get-random-password-refusal-precedence-and-punctuation-set#task#4 and secretsmanager-random-password-space-only-pool-refused#task#1
  expected: HTTP 400, $.__type = "InvalidRequestException", $.Message = "All characters have been excluded from selection."
  actual:   HTTP 400, $.__type = "InvalidParameterException", $.Message = "All characters of the desired type have been excluded."
  detail: "$.__type: value_mismatch (expected 'InvalidRequestException', got 'InvalidParameterException')\n$.Message: value_mismatch (expected 'All characters have been excluded from selection.', got 'All characters of the desired type have been excluded.')"
  Message breakdown: AWS's "All characters have been excluded from selection." is entirely fixed text — no request- or state-derived part. The emulator's sentence is not AWS's wording for this error class, and the error class itself is wrong.
  Smithy: GetRandomPassword errors = InternalServiceError (server, 500), InvalidParameterException (client, 400), InvalidRequestException (client, 400).

Cause 2 — divergence cluster service=secretsmanager|ListSecretVersionIds|status=200->200|keys=$.Versions[0] (1 affected step):
  fixture secretsmanager-update-secret-metadata-only-mints-no-version, step task#7
  expected $.Versions[0]: {'VersionId': <the AWSCURRENT version id>, 'VersionStages': ['AWSCURRENT'], 'CreatedDate': <shaped-not-asserted>, 'KmsKeyIds': ['DefaultEncryptionKey']}
  actual   $.Versions[0]: {'VersionId': <same version id>, 'VersionStages': ['AWSCURRENT'], 'CreatedDate': <per-run epoch>, 'KmsKeyIds': ['alias/aws/secretsmanager']}
  Only KmsKeyIds diverges: the expected value is the fixed sentinel token 'DefaultEncryptionKey'; CreatedDate is recorded as <shaped-not-asserted> and its per-run value is not a requirement.
  Smithy: SecretVersionsListEntry.KmsKeyIds — "The KMS keys used to encrypt the secret version." (the sentinel itself is recorded behavior only).

## Steps to Reproduce
Cause 1:
1. Call secretsmanager GetRandomPassword with ExcludeUppercase=true, ExcludeLowercase=true, ExcludeNumbers=true and ExcludePunctuation=true, IncludeSpace omitted (default false) — fixture secretsmanager-get-random-password-refusal-precedence-and-punctuation-set, step task#2.
2. Observe HTTP 400 with __type "InvalidParameterException" and Message "All characters of the desired type have been excluded."; AWS answers HTTP 400 with __type "InvalidRequestException" and Message "All characters have been excluded from selection."
3. Repeat with RequireEachIncludedType=true added (same fixture, task#4) and with a pool reduced to the space character only (secretsmanager-random-password-space-only-pool-refused#task#1) — the identical wrong code and sentence come back, confirming one guard behind all three.
4. Control (already passing, must keep passing): GetRandomPassword with no arguments returns a 32-character password, and the per-class exclusion / IncludeSpace / ExcludeCharacters assertions in the same fixtures succeed.

Cause 2:
1. CreateSecret with no KmsKeyId so the version is encrypted with the service default key, then UpdateSecret with metadata only (no SecretString/SecretBinary) so no new version is minted — fixture secretsmanager-update-secret-metadata-only-mints-no-version.
2. Call ListSecretVersionIds on that secret (step task#7).
3. Observe Versions[0].KmsKeyIds = ['alias/aws/secretsmanager']; AWS reports ['DefaultEncryptionKey'] for a default-encrypted version. VersionId, VersionStages and the 200 status already match.
4. Control: create a secret with an explicit customer-managed KmsKeyId and confirm ListSecretVersionIds still reports that key for its versions.

Re-replay both fixtures listed in Issue-Trace/Issue-Trace-Ids to confirm the fix.
