Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-dataset-description-update-and-listing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-dataset-description-update-and-listing bedrock-agentcore-control-dataset-draft-examples-add-list-delete bedrock-agentcore-control-dataset-examples-update-in-place bedrock-agentcore-control-dataset-version-publish-freezes-examples bedrock-agentcore-control-dataset-published-versions-newest-first memory-timestamps-epoch-seconds-millisecond-precision workload-identity-timestamps-epoch-seconds-millisecond-precision bedrock-agentcore-control-policy-engine-and-policy-updates api-key-credential-provider-update-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.downloadUrlExpiresAt
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.downloadUrl
Issue-Key: bedrock-agentcore-control|ListDatasets|2xx->2xx|$.datasets[*]
Issue-Key: bedrock-agentcore-control|GetMemory|2xx->2xx|$.memory.createdAt
Issue-Key: bedrock-agentcore-control|GetMemory|2xx->2xx|$.memory.updatedAt
Issue-Key: bedrock-agentcore-control|CreateWorkloadIdentity|2xx->2xx|$.allowedResourceOauth2ReturnUrls
Issue-Key: bedrock-agentcore-control|GetWorkloadIdentity|2xx->2xx|$.allowedResourceOauth2ReturnUrls
Issue-Key: bedrock-agentcore-control|GetWorkloadIdentity|2xx->2xx|$.createdTime
Issue-Key: bedrock-agentcore-control|GetWorkloadIdentity|2xx->2xx|$.lastUpdatedTime
Issue-Key: bedrock-agentcore-control|UpdatePolicy|2xx->2xx|$.statusReasons[*]
Issue-Key: bedrock-agentcore-control|CreateApiKeyCredentialProvider|2xx->2xx|$.apiKeySecretArn.secretArn
Issue-Related: 20261207T054338Z-bedrock-agentcore-control-3-net-new-causes-updatememory.md
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Response bodies omit modeled members and mis-shape the API key secret ARN

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataset

## Description
8 causes. Each is a response whose body is missing a member AWS populates (or, in cause 8, populates a member with a value that does not match the AWS ARN shape). The shared fault is that these operations' response builders project only the subset of state they happen to track, instead of the full modeled output shape.

Cause 1 of 8: GetDataset omits downloadUrlExpiresAt.
AWS: Smithy: GetDatasetResponse.downloadUrlExpiresAt (Timestamp) and .downloadUrl (sensitive DownloadUrl) are modeled output members; the recording shows AWS returning downloadUrlExpiresAt on a dataset read.
Emulator: 200 but $.downloadUrlExpiresAt is absent (and $.createdAt/$.updatedAt also diverge in shape — see the epoch-precision issue).
Why: a client that uses the dataset download URL has no expiry to honour and cannot tell when to re-fetch.
Fix: the GetDataset handler's response projection and the dataset state that must hold the download-URL expiry.
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#task#2.

Cause 2 of 8: GetDataset omits downloadUrl as well on a published dataset.
AWS: Smithy: GetDatasetResponse.downloadUrl plus .downloadUrlExpiresAt; the recording shows both present after a version has been published.
Emulator: 200 with both $.downloadUrl and $.downloadUrlExpiresAt absent.
Why: the published-dataset export path is unreachable for a client — there is no URL to download.
Fix: the GetDataset handler (presigned-download projection) and dataset-version state.
Traces: bedrock-agentcore-control-dataset-published-versions-newest-first#task#5.

Cause 3 of 8: ListDatasets returns a summary carrying a member AWS does not return there.
AWS: recorded behavior only — the recorded ListDatasets summary carries datasetArn, datasetId, datasetName, description, draftStatus, exampleCount, exampleCountByField, status, createdAt and updatedAt, and does NOT carry schemaType.
Emulator: 200 with an extra `schemaType` key in each $.datasets[i] element (value AGENTCORE_EVALUATION_PREDEFINED_V1).
Why: a client that round-trips the summary, or that validates the listing against the recorded summary projection, sees a field the service does not report at this level.
Fix: the ListDatasets handler's summary projection.
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#task#6.

Cause 4 of 8: GetMemory omits memory.extractionHealth.
AWS: recorded behavior only for the member's placement — the recorded GetMemory response carries $.memory.extractionHealth with failedMemoryExtractionJobCount.
Emulator: 200 with $.memory.extractionHealth absent.
Why: a client cannot observe extraction health and treats a memory with failing extraction jobs as healthy.
Fix: the GetMemory handler's Memory projection / memory state.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#2. Related open issue 20261207T054338Z-bedrock-agentcore-control-3-net-new-causes-updatememory.md reports the same omission on a different fixture; this replay step is NOT owned by it, so it is filed here and must be re-replayed.

Cause 5 of 8: CreateWorkloadIdentity omits allowedResourceOauth2ReturnUrls.
AWS: Smithy: CreateWorkloadIdentityResponse.allowedResourceOauth2ReturnUrls (ResourceOauth2ReturnUrlListType) is a modeled output member; the recording shows AWS returning it as an empty list when the request supplied none.
Emulator: 201 with $.allowedResourceOauth2ReturnUrls absent instead of [].
Why: a client that iterates the returned list gets a null and must special-case the emulator; absent and empty are different answers.
Fix: the CreateWorkloadIdentity response serializer (emit the modeled empty list).
Traces: workload-identity-timestamps-epoch-seconds-millisecond-precision#task#1.

Cause 6 of 8: GetWorkloadIdentity omits allowedResourceOauth2ReturnUrls.
AWS: Smithy: GetWorkloadIdentityResponse.allowedResourceOauth2ReturnUrls, same shape; recorded as [].
Emulator: 200 with the member absent (its createdTime/lastUpdatedTime also carry microsecond precision — see the epoch-precision issue).
Fix: the GetWorkloadIdentity response serializer.
Traces: workload-identity-timestamps-epoch-seconds-millisecond-precision#task#2.

Cause 7 of 8: UpdatePolicy returns an empty statusReasons list.
AWS: Smithy: Policy.statusReasons is REQUIRED ("Additional information about the policy status"); the recording shows UpdatePolicy returning a one-element list whose text states that the update was initiated by the caller.
Emulator: 202 with $.statusReasons[0] absent (the list is empty).
Why: a client polling an updating policy has no reason text to surface or to distinguish an update in flight from a failure.
Fix: the UpdatePolicy handler must record a status reason on the policy state transition.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#9. Related open issue 20261112T141622Z-bedrock-agentcore-control-deletepolicy-returns-an-empty-statusreasons-list-instead-of.md covers DeletePolicy only and does not cover UpdatePolicy.

Cause 8 of 8: CreateApiKeyCredentialProvider builds a Secrets Manager ARN of the wrong shape.
AWS: Smithy: Secret.secretArn must match ^arn:(aws|aws-us-gov):secretsmanager:[A-Za-z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$. The recording shows AWS minting the secret name as `bedrock-agentcore-identity!default/apikey/<provider-name>` — the provider namespace separated from the path by '!' — followed by Secrets Manager's own 6-character random suffix appended after a '-'.
Emulator: 201 with secretArn of the form `...:secret:bedrock-agentcore-identity/default/apikey/<provider-name>-<6 chars>`: it uses '/' where AWS uses '!'.
Why: a client that parses the secret name to recover the identity namespace, or that constructs the same name to call Secrets Manager directly, resolves a different secret. The random suffix itself is a per-run value and is not part of the requirement; the '!' separator is.
Fix: the CreateApiKeyCredentialProvider handler's secret-name construction.
Traces: api-key-credential-provider-update-validation#setup#1.

## Evidence
Replay of simparity-wire-aws-v1. GetDataset 200: `$.downloadUrlExpiresAt: missing (expected '<shaped-not-asserted>', got None)`; on the published-version fixture also `$.downloadUrl: missing`. ListDatasets 200: the emulator element carries an extra `'schemaType': 'AGENTCORE_EVALUATION_PREDEFINED_V1'` not present in the recorded element. GetMemory 200: `$.memory.extractionHealth: missing (expected {'failedMemoryExtractionJobCount': 0}, got None)`. CreateWorkloadIdentity 201 and GetWorkloadIdentity 200: `$.allowedResourceOauth2ReturnUrls: missing (expected [], got None)`. UpdatePolicy 202: `$.statusReasons[0]: missing (expected 'Update initiated by user', got None)`. CreateApiKeyCredentialProvider 201: `$.apiKeySecretArn.secretArn: value_mismatch (expected 'arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/<name>-<suffix>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity/default/apikey/<name>-<suffix>')`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-dataset-description-update-and-listing step task#2 (GetDataset) — $.downloadUrlExpiresAt is absent; step task#6 (ListDatasets) — the summary carries schemaType.
3. Replay bedrock-agentcore-control-dataset-published-versions-newest-first step task#5 — both $.downloadUrl and $.downloadUrlExpiresAt absent.
4. Replay memory-timestamps-epoch-seconds-millisecond-precision step task#2 — $.memory.extractionHealth absent.
5. Replay workload-identity-timestamps-epoch-seconds-millisecond-precision steps task#1 and task#2 — $.allowedResourceOauth2ReturnUrls absent.
6. Replay bedrock-agentcore-control-policy-engine-and-policy-updates step task#9 — $.statusReasons is empty.
7. Replay api-key-credential-provider-update-validation step setup#1 — the secret name uses '/' instead of '!' after bedrock-agentcore-identity.
