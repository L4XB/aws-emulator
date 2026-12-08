Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-azure-blob-location-update
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-azure-blob-location-update
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|DescribeLocationAzureBlob|2xx->2xx|$.ManagedSecretConfig.SecretArn
Issue-Commit: fdf86b4e801112640c91a8b23bc2a853e28ae933

# DataSync DescribeLocationAzureBlob reports a managed-secret ARN whose form diverges from AWS

> _Note: this issue was identified against the code base at commit `fdf86b4e801112640c91a8b23bc2a853e28ae933`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocationAzureBlob

## Description
One cause.

Cause 1 of 1: DescribeLocationAzureBlob returns a `ManagedSecretConfig.SecretArn` whose value does not satisfy the shape the recorded AWS response carries for that member (fixture datasync-azure-blob-location-update, step task#3, read of an Azure Blob location whose credential DataSync manages after an UpdateLocationAzureBlob).

AWS: recorded behavior only for the exact text of the identifier — the Smithy model constrains the member only loosely (ManagedSecretConfig.SecretArn -> SecretArn, @length 0..2048, pattern `^(arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):secretsmanager:[a-z\-0-9]+:[0-9]{12}:secret:.*|)$`; DescribeLocationAzureBlob output members LocationArn, LocationUri, AuthenticationType, FederatedIdentity, BlobType, AccessTier, AgentArns, CreationTime, ManagedSecretConfig, CmkSecretConfig, CustomSecretConfig). The recording for this step DOES carry `ManagedSecretConfig.SecretArn` (so reporting the member, and reporting it rather than CmkSecretConfig/CustomSecretConfig, is correct), and the fixture pins that member by SHAPE rather than by the recorded literal, because the secret handle is a per-account generated value. The shaped parts of such an ARN are: the fixed text `arn:aws:secretsmanager:`, then the region from the caller's credential scope, then the 12-digit account, then the fixed text `:secret:datasync!` (the namespace Secrets Manager reserves for secrets DataSync manages), then the per-location identifier DataSync mints, then `-` and the six characters Secrets Manager appends to every secret name it hands out. Status 200 is correct on both sides; the whole divergence is the per-location identifier segment.

Emulator: the replay reports `$.ManagedSecretConfig.SecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:datasync!019f066349985ca7839a589b0a3ab050-oae5GL')` — i.e. the emulator's value is well-formed as a Secrets Manager ARN and satisfies the modelled pattern, but it does not satisfy the recorded member's shape, so a client that parses the DataSync-managed secret name gets a segment AWS would not have produced. The identifier the emulator puts after `datasync!` is a name-based UUID rendered WITHOUT its hyphens (32 bare hex characters). Hypothesis: the shape the recording pins is a hyphenated UUID (8-4-4-4-12) in that position, which the emulator's unhyphenated 32-hex rendering cannot match; the emulator chose the unhyphenated form deliberately so that the only hyphen in the resource segment is the one before the six-character suffix (see the doc comment on `managed_secret_arn` in the datasync state module).

Why: the reported SecretArn is the handle a client is expected to use — grant access to it in an IAM policy, audit it, pass it back in a secret-configuration member, or split the name from the six-character suffix to recover the secret name. A client that validates or parses that name (for example matching the `datasync!<uuid>` form, or extracting the UUID to correlate the secret with the location) accepts the AWS value and rejects or mis-parses the emulator's, so the location looks to it like it has no usable managed secret even though the describe succeeded. Nothing else about the response diverges, so the failure surfaces only in the client's handling of this one string.

Fix: the managed-secret ARN minting in this service's state — `managed_secret_arn` / `secrets_manager_arn_suffix`, which `LocationSecret::reported()` hands to the DescribeLocation* responses — not the DescribeLocationAzureBlob handler, which only projects what state recorded. The handle must stay a pure function of the location (same value on every read, unchanged by an update that only replaces the credential inside the secret or re-encrypts it, which the emulator already gets right); only the rendering of the identifier segment is wrong, and it must be rendered in the form AWS reports.

Traces: datasync-azure-blob-location-update#task#3 (DescribeLocationAzureBlob, 200 vs 200, key $.ManagedSecretConfig.SecretArn). This cluster has one member; no other fixture step in the corpus diverges on it.

Not covered by an existing open issue: the only other datasync divergence in this replay (UpdateTask / LogLevelSetWithNoLogGroup) is already owned by 20261207T040757Z-datasync-updatetask-rejects-loglevel-without-a-log-group.md, and the open issue 20261029T180920Z-datasync-task-reads-never-settle-to-available-omit.md concerns task reads, not location secret reporting.

## Evidence
Replay of fixture `datasync-azure-blob-location-update`, step `task#3`, operation DescribeLocationAzureBlob, verdict mismatch, divergence_key `service=datasync|DescribeLocationAzureBlob|status=200->200|keys=$.ManagedSecretConfig.SecretArn`.

Expected (recorded AWS response): HTTP 200 with `ManagedSecretConfig.SecretArn` present, pinned by shape — `arn:aws:secretsmanager:<region>:<account-id>:secret:datasync!<per-location identifier>-<six Secrets Manager characters>`, where `arn:aws:secretsmanager:`, `:secret:` and `datasync!` are fixed text and the region/account/identifier/suffix come from the request scope and the service's state.

Actual (emulator): HTTP 200 with `ManagedSecretConfig.SecretArn = arn:aws:secretsmanager:us-west-2:000000000000:secret:datasync!019f066349985ca7839a589b0a3ab050-oae5GL`. The replay detail: `$.ManagedSecretConfig.SecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:datasync!019f066349985ca7839a589b0a3ab050-oae5GL')`. The region (`us-west-2`), the emulator account (`000000000000`) and the particular identifier/suffix are per-environment values and are NOT the requirement; the form of the segment after `datasync!` is.

Source of the emulator value: `managed_secret_arn(region, location_arn)` in services/service-com-amazonaws-datasync-fmrsservice/src/state.rs (~line 1668) builds `secret:datasync!{uuid5(location_arn).simple()}-{secrets_manager_arn_suffix(location_arn)}` — `.simple()` is the unhyphenated 32-hex rendering; `secrets_manager_arn_suffix` (~line 1712) draws six alphanumerics. It reaches the response through `LocationSecret::reported()` (~line 390) and services/service-com-amazonaws-datasync-fmrsservice/src/ops/describe_location_azure_blob.rs line 204-224. Model consulted with smithy_query on services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json (operation DescribeLocationAzureBlob; shapes ManagedSecretConfig, SecretArn).

## Steps to Reproduce
1. Boot the emulator from this checkout and point a DataSync client at it.
2. Replay fixture `datasync-azure-blob-location-update`: create an Azure Blob transfer location with `AuthenticationType=SAS` and a `SasConfiguration` token, then call UpdateLocationAzureBlob on it, then call DescribeLocationAzureBlob with the returned `LocationArn` (step `task#3`).
3. Read `ManagedSecretConfig.SecretArn` from the 200 response: the segment after `:secret:datasync!` is 32 unhyphenated hex characters followed by `-` and six characters, which does not match the form the recorded AWS response for that step carries.
4. Re-replay the corpus (`replay_wire_corpus`) and confirm `datasync-azure-blob-location-update#task#3` passes; the ARN must still be identical on every read of the same location and unchanged by an update that only replaces the credential inside the managed secret.
