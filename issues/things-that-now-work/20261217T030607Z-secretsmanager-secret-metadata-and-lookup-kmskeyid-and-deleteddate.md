Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-replica-secret-refuses-writes-and-deletes
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-replica-secret-refuses-writes-and-deletes secretsmanager-list-secrets-primary-region-filter-matching secretsmanager-delete-secret-refusal-precedence secretsmanager-list-secrets-description-filter-word-matching secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum secretsmanager-update-secret-metadata-only-mints-no-version
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.KmsKeyId
Issue-Key: secretsmanager|ListSecrets|2xx->2xx|$.SecretList[*].KmsKeyId
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.DeletedDate
Issue-Key: secretsmanager|ListSecrets|2xx->2xx|$.SecretList[*]
Issue-Key: secretsmanager|DescribeSecret|4xx->2xx|$.Message
Issue-Key: secretsmanager|DescribeSecret|4xx->2xx|$.__type
Issue-Key: secretsmanager|DescribeSecret|4xx->2xx|status
Issue-Related: 20261217T030607Z-secretsmanager-staging-labels-awspending-survives-an-awscurrent-move.md
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager secret metadata and lookup: KmsKeyId and DeletedDate omitted, filters and id resolution wrong

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecret

## Description
Six net-new root causes in secretsmanager's metadata projections and secret-id resolution. None was marked ALREADY FILED or OWNED. (The open issue 20261214T131014Z-evs-getenvironment-wrong-behavior--r6.md makes the same observation about a default aws/secretsmanager key, but for the EVS service and with no secretsmanager replay key.)

Cause 1 of 6: DescribeSecret omits KmsKeyId for a secret encrypted with the service default key.
AWS: Smithy DescribeSecret's output carries KmsKeyId (KmsKeyIdType, @length 0..2048). For a secret created without an explicit KmsKeyId, DescribeSecret reports KmsKeyId as the service default alias "alias/aws/secretsmanager" — a fixed value, not a per-account id.
Emulator: the KmsKeyId member is absent from the response.
Why: a client reading the secret's encryption key gets nothing and cannot tell a default-key secret from one with no reported key; key-policy and compliance checks that assert on the alias all fail.
Fix: the DescribeSecret output projection and the secret's state — default the key to the service alias at creation and surface it.
Traces: secretsmanager-replica-secret-refuses-writes-and-deletes#task#11 (cluster also covers task#15).

Cause 2 of 6: ListSecrets omits the same KmsKeyId on its entries.
AWS: each SecretListEntry in ListSecrets reports KmsKeyId "alias/aws/secretsmanager" for a default-key secret, matching DescribeSecret.
Emulator: SecretList entries have no KmsKeyId member.
Why: an inventory sweep over ListSecrets cannot see any secret's encryption key, so it reports every secret as unkeyed.
Fix: the SecretListEntry projection in the ListSecrets handler (same state defect as Cause 1).
Traces: secretsmanager-list-secrets-primary-region-filter-matching#task#8 (cluster also covers task#9).

Cause 3 of 6: DescribeSecret omits DeletedDate for a secret scheduled for deletion.
AWS: DescribeSecret's output carries DeletedDate (timestamp). Once a secret is scheduled for deletion, DeletedDate is present and holds the moment the deletion was scheduled.
Emulator: the DeletedDate member is absent even though the secret is scheduled for deletion.
Why: the only metadata signal distinguishing a scheduled-for-deletion secret from a live one is gone, so clients and operators cannot detect pending deletions or compute the remaining recovery window.
Fix: DescribeSecret's output projection and the deletion-scheduling state in the DeleteSecret handler.
Traces: secretsmanager-delete-secret-refusal-precedence#task#12.

Cause 4 of 6: the ListSecrets description filter does not match the way AWS tokenises descriptions.
AWS: ListSecrets takes Filters (FiltersListType, @length 0..10) whose Key is a FilterNameStringType — description, name, tag-key, tag-value, primary-region, owning-service or all. A description filter value matches a secret whose Description contains that word, with the description split on non-alphanumeric separators such as '-' and '.' (so a value matching any one of those words selects the secret); the "all" key matches across the same fields. The matching secret is returned in SecretList with its ARN, Name, Description, CreatedDate, LastChangedDate and SecretVersionsToStages.
Emulator: SecretList comes back without the entry AWS returns — the filter matches nothing.
Why: filtered listings silently return fewer secrets than exist, so a client that locates secrets by description or by the "all" token finds none and concludes the secret is absent.
Fix: the filter matching in the ListSecrets handler — tokenise Description on non-alphanumeric separators and apply the same matching to the "all" key.
Traces: secretsmanager-list-secrets-description-filter-word-matching#task#15 (cluster also covers secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#4, task#5).

Cause 5 of 6: a secret id AWS does not resolve is resolved by the emulator.
AWS: DescribeSecret resolves a SecretId given as a name or as a full ARN, and tolerates only the documented partial-ARN form; an id outside that form does not resolve and the call is refused HTTP 400 with {"__type": "ResourceNotFoundException", "Message": "Secrets Manager can't find the specified secret."} — entirely fixed text (recorded behavior for which partial forms resolve).
Emulator: the call answers HTTP 200 and serves the secret's metadata.
Why: the emulator resolves identifiers production rejects, so a client builds secret references that look valid in test and 404 in production, and the modeled ResourceNotFoundException is never raised.
Fix: the shared SecretId resolution used by DescribeSecret — accept only the name, the full ARN and the documented partial-ARN form.
Traces: secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#3.

Cause 6 of 6: ListSecretVersionIds reports the wrong KmsKeyIds token for a default-key version.
AWS: each entry of ListSecretVersionIds' Versions list carries KmsKeyIds; for a version encrypted with the service default key the single entry is the fixed token "DefaultEncryptionKey" — ListSecretVersionIds names the default key differently from DescribeSecret/ListSecrets, which use the alias.
Emulator: the entry is "alias/aws/secretsmanager".
Why: a client that keys off the version-level token to recognise default-key versions never matches, and the two projections of the same fact become inconsistent with AWS in opposite directions.
Fix: the Versions projection in the ListSecretVersionIds handler — emit the version-level default-key token.
Traces: secretsmanager-update-secret-metadata-only-mints-no-version#task#7.

## Evidence
Cause 1 (secretsmanager-replica-secret-refuses-writes-and-deletes#task#11): $.KmsKeyId expected "alias/aws/secretsmanager", got no member (HTTP 200 both sides).
Cause 2 (secretsmanager-list-secrets-primary-region-filter-matching#task#8): $.SecretList[0].KmsKeyId expected "alias/aws/secretsmanager", got no member.
Cause 3 (secretsmanager-delete-secret-refusal-precedence#task#12): $.DeletedDate expected present (timestamp, value not asserted), got no member.
Cause 4 (secretsmanager-list-secrets-description-filter-word-matching#task#15): $.SecretList[0] expected the matching secret (ARN, Name, Description "alpha beta-gamma delta.epsilon", CreatedDate, LastChangedDate, SecretVersionsToStages {<versionId>: ["AWSCURRENT"]}); got no entry. The description text and ids are this recording's values; the requirement is that a filter value matching any separator-delimited word of the description selects the secret.
Cause 5 (secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#3): expected HTTP 400 with {"__type": "ResourceNotFoundException", "Message": "Secrets Manager can't find the specified secret."}; got HTTP 200 with neither member.
Cause 6 (secretsmanager-update-secret-metadata-only-mints-no-version#task#7): $.Versions[0].KmsKeyIds expected ["DefaultEncryptionKey"], got ["alias/aws/secretsmanager"] (the version id and CreatedDate matched / were not asserted).

## Steps to Reproduce
Cause 1: CreateSecret with no KmsKeyId, then DescribeSecret(SecretId) — no KmsKeyId is reported.
Cause 2: same secret, ListSecrets() — the entry has no KmsKeyId.
Cause 3: CreateSecret, DeleteSecret(SecretId, RecoveryWindowInDays=<in range>), then DescribeSecret(SecretId) — no DeletedDate.
Cause 4: CreateSecret with Description "alpha beta-gamma delta.epsilon", then ListSecrets(Filters=[{Key: "description", Values: ["gamma"]}]) and the same value under Key "all" — SecretList is empty.
Cause 5: CreateSecret, then DescribeSecret with a partial-ARN form of that secret's ARN that AWS does not resolve — answers 200 instead of ResourceNotFoundException.
Cause 6: CreateSecret with no KmsKeyId, then ListSecretVersionIds(SecretId) — KmsKeyIds is the alias instead of "DefaultEncryptionKey".
