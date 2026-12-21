Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-provider-none-scheme-domain-rules
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-provider-none-scheme-domain-rules iam-workload-identity-provider-resource-policy-account-scope-refused iam-workload-identity-provider-spiffe-lifecycle
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners
Issue-Key: iam|GetWorkloadIdentityProvider|2xx->2xx|$.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.OutboundSigners
Issue-Key: iam|GetWorkloadIdentityProvider|2xx->2xx|$.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.Tags
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.Jwt.member
Issue-Key: iam|GetWorkloadIdentityProvider|2xx->2xx|$.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.OutboundSigners.BundleEndpointUrl
Issue-Key: iam|GetWorkloadIdentityProvider|2xx->2xx|$.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.OutboundSigners.Jwt.member
Issue-Related: 20261221T045001Z-iam-workload-identity-provider-reads-diverge-createworkloadidentityprovider-omits.md
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# iam workload identity provider representation diverges: Tags/Description dropped and OutboundSigners wrong per scheme

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadIdentityProvider

## Description
Five net-new causes in the provider representation the iam emulator serializes for CreateWorkloadIdentityProvider and GetWorkloadIdentityProvider. Every one replays with status 200; what diverges is which members the body carries and what the OutboundSigners block contains. All five must be closed.

Related but NOT covering: open issue 20261221T045001Z-iam-workload-identity-provider-reads-diverge-createworkloadidentityprovider-omits.md describes the same family of omissions against the sts-trust-bundles-account-provider-lifecycle fixture. Replay reports all five clusters here with owned_by empty — none of these steps' replay keys is carried by that issue, and the SPIFFE causes below have moved on from it (the emulator now emits ONE Jwt signer rather than none), so they are filed separately.

Cause 1 of 5: CreateWorkloadIdentityProvider drops the Description and Tags elements and emits an OutboundSigners block for a NONE-scheme provider.
AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json) — CreateWorkloadIdentityProvider output carries Arn, ResourceScope, ProviderName, ProviderId, Description (workloadIdentityProviderDescriptionType, @length 0..255), Scheme, WorkloadIdentityDomain, OutboundSigners (WorkloadIdentityOutboundSigners) and Tags (tagListType, @length 0..50), plus CreateDate. In the query protocol an optional-but-present empty member is serialized as an empty element, which is what the recording shows: Description and Tags are present-and-empty when the request supplied neither. The scheme enum documents NONE as rendering 'the path alone, with neither the spiffe:// prefix nor the domain', and WorkloadIdentityOutboundSigners is documented as the provider's SPIFFE/OIDC signing material (OidcIssuerUri is 'the OIDC discovery root', BundleEndpointUrl 'the SPIFFE trust bundle endpoint for the provider's trust domain'). Recorded behavior: a NONE-scheme provider's create response carries NO OutboundSigners member at all. Hypothesis: a NONE-scheme provider has no trust domain, so IAM mints no outbound signing material for it.
Emulator: status 200 and the identity scalars replay, but $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.Description is missing where an empty element is expected, Result.Tags is likewise missing, and Result.OutboundSigners is present where AWS emits none — carrying a Jwt signer, an OidcIssuerUri and a BundleEndpointUrl built from the raw data-listener socket.
Why: a client reading back Description/Tags (console, IaC drift detection, tag tooling) sees absent members where AWS returns present-but-empty ones and reports spurious drift; and a relying party that keys off the presence of OutboundSigners to decide a provider issues SPIFFE/JWT credentials is told a NONE-scheme provider publishes an OIDC issuer and trust bundle that it does not.
Fix: the CreateWorkloadIdentityProvider handler and its response serializer in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ plus the provider record in that crate's state — serialize Description and Tags unconditionally, and create/serialize outbound signing material only for the scheme that has a trust domain.
Traces: iam-workload-identity-provider-none-scheme-domain-rules#task#4.

Cause 2 of 5: GetWorkloadIdentityProvider repeats the same divergence on read-back for a NONE-scheme provider — Tags omitted and OutboundSigners present.
AWS: Smithy GetWorkloadIdentityProvider output is the same member set as the create output (Arn, ResourceScope, ProviderName, ProviderId, Description, Scheme, WorkloadIdentityDomain, OutboundSigners, Tags, CreateDate); recorded behavior for a NONE-scheme provider is a present-and-empty Tags element and no OutboundSigners member.
Emulator: status 200, but Result.Tags is missing and Result.OutboundSigners is present with the same fabricated Jwt signer / OidcIssuerUri / BundleEndpointUrl.
Why: read-back is the path every poll-after-create client takes, so the drift above is observed on every subsequent describe, not only at create time.
Fix: the GetWorkloadIdentityProvider handler/serializer in the same crate — it must project the stored provider record the same way the create response does once that record is correct.
Traces: iam-workload-identity-provider-none-scheme-domain-rules#task#5.

Cause 3 of 5: GetWorkloadIdentityProvider omits the Tags element independently of scheme.
AWS: Smithy GetWorkloadIdentityProvider output carries Tags (tagListType, @length 0..50); recorded behavior is a present-and-empty Tags element for a provider with no tags attached.
Emulator: status 200 with every other asserted member matching, but Result.Tags is missing.
Why: tag-based tooling distinguishes 'no tags' (empty element) from 'the field was not returned'; an absent member makes it unable to confirm it read the provider's tag set at all.
Fix: the GetWorkloadIdentityProvider response serializer in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — emit the Tags element even when the list is empty.
Traces: iam-workload-identity-provider-resource-policy-account-scope-refused#task#7.

Cause 4 of 5: CreateWorkloadIdentityProvider reports only ONE JWT outbound signer for a SPIFFE provider instead of one per supported signing algorithm.
AWS: Smithy WorkloadIdentityOutboundSigners.Jwt targets workloadIdentityJwtOutboundSignerListType (@length 0..10) and is documented 'The provider's JSON Web Token (JWT) outbound signers, ONE FOR EACH SUPPORTED SIGNING ALGORITHM, created with the provider'; the enclosing structure's doc adds that 'A format with no signer reports an empty list, a format in the middle of a rotation reports both entries'. Recorded behavior: a freshly created SPIFFE provider reports a Jwt LIST with one entry per supported algorithm — the recording shows an RSA entry (SigningAlgorithm RS256, Configuration.KeyAlgorithm RSA_2048) and an ECC entry (SigningAlgorithm ES384, Configuration.KeyAlgorithm ECC_NIST_P384), each with a StartSigningTime. The requirement is that Jwt is a LIST carrying an entry for every algorithm the provider signs under, each with SigningAlgorithm + Configuration.KeyAlgorithm + StartSigningTime; the particular instants and the generated ProviderId are one run's values.
Emulator: status 200, but OutboundSigners.Jwt.member is a single object (the ES384/ECC_NIST_P384 entry) rather than the multi-entry list — the RSA signer is absent entirely, and a single member also serializes as a scalar rather than a list.
Why: a SPIFFE/OIDC relying party reads Jwt to learn which JWS algorithms the provider signs under before it validates a JWT SVID. With only the ECC signer advertised, any credential signed under RS256 is rejected as signed by an unknown key, and SDKs that expect a list cannot parse a single serialized member into one.
Fix: the CreateWorkloadIdentityProvider handler plus the provider record in that crate's state — mint one JWT signer per supported signing algorithm with the provider, and serialize Jwt as a list even for a single entry.
Traces: iam-workload-identity-provider-spiffe-lifecycle#task#1.

Cause 5 of 5: GetWorkloadIdentityProvider repeats the single-signer divergence and advertises a trust-bundle endpoint URL that identifies no servable resource.
AWS: Smithy WorkloadIdentityOutboundSigners.BundleEndpointUrl (workloadIdentitySignerUriType, @length 1..255) is documented as 'The SPIFFE trust bundle endpoint for the provider's trust domain', and the structure doc states there is 'one OidcIssuerUri and one BundleEndpointUrl per provider, covering every signer reported here'. Recorded behavior: the bundle endpoint is the provider-scoped '/workload-identity-provider/<ProviderId>/bundle' resource, i.e. a URL that actually resolves to the trust bundle the provider publishes. The host and port vary per environment and are not a requirement; the URL FORM and the fact that it identifies a retrievable bundle are.
Emulator: status 200, but OutboundSigners.Jwt.member is again the single ES384 object instead of the full list, and BundleEndpointUrl is reported resource_not_identified — it advertises '.../workload-identity-provider/<ProviderId>/trust-bundle', a path the emulator does not serve as the provider's bundle resource.
Why: a SPIFFE workload fetches the trust bundle from exactly this URL to build its trust domain's root set; a URL that resolves to nothing breaks bundle refresh entirely, and the mismatch is silent until a credential fails to verify.
Fix: the GetWorkloadIdentityProvider response serializer and the provider endpoint derivation in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — derive the bundle URL from the provider's published bundle resource (the path the emulator actually serves) and serialize the full signer list.
Traces: iam-workload-identity-provider-spiffe-lifecycle#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 375 fixtures replayed, 3019 steps, 2737 passed, 242 mismatched, score 90.7%, 37 divergence clusters. All five clusters below are reported with stub_path empty and owned_by empty.

Cause 1 — fixture iam-workload-identity-provider-none-scheme-domain-rules, step task#4, operation CreateWorkloadIdentityProvider, expected 200, actual 200:
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.Description: missing (expected '', got None)
  $...Result.Tags: missing (expected '', got None)
  $...Result.OutboundSigners: unexpected_present (expected None, got {'X509': '', 'Jwt': {'member': {'SigningAlgorithm': 'ES384', 'Configuration': {'KeyAlgorithm': 'ECC_NIST_P384'}, 'StartSigningTime': '2026-12-21T05:15:38.716Z'}}, 'OidcIssuerUri': 'https://127.0.0.1:43375/workload-identity-provider/AWPAOWVOJOY3VBWOJCSHY', 'BundleEndpointUrl': 'https://127.0.0.1:43375/workload-identity-provider/AWPAOWVOJOY3VBWOJCSHY/trust-bundle'})
  (the host:port, the generated ProviderId and the StartSigningTime instant are one run's values; the requirement is that OutboundSigners is absent for a NONE-scheme provider and that Description/Tags are serialized even when empty.)

Cause 2 — same fixture, step task#5, operation GetWorkloadIdentityProvider, expected 200, actual 200:
  $.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.Tags: missing (expected '', got None)
  $...Result.OutboundSigners: unexpected_present (expected None, got the same block as above)

Cause 3 — fixture iam-workload-identity-provider-resource-policy-account-scope-refused, step task#7, operation GetWorkloadIdentityProvider, expected 200, actual 200:
  $.GetWorkloadIdentityProviderResponse.GetWorkloadIdentityProviderResult.Tags: missing (expected '', got None)

Cause 4 — fixture iam-workload-identity-provider-spiffe-lifecycle, step task#1, operation CreateWorkloadIdentityProvider, expected 200, actual 200:
  $...Result.OutboundSigners.Jwt.member: type_mismatch
    expected [{'SigningAlgorithm': 'RS256', 'Configuration': {'KeyAlgorithm': 'RSA_2048'}, 'StartSigningTime': '<shaped-not-asserted>'}, {'SigningAlgorithm': 'ES384', 'Configuration': {'KeyAlgorithm': 'ECC_NIST_P384'}, 'StartSigningTime': '<shaped-not-asserted>'}]
    got      {'SigningAlgorithm': 'ES384', 'Configuration': {'KeyAlgorithm': 'ECC_NIST_P384'}, 'StartSigningTime': '2026-12-21T05:15:41.643Z'}
  $...Result.OutboundSigners.BundleEndpointUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36227/workload-identity-provider/AWPABGXEQES5NRCCJJWAN/trust-bundle')

Cause 5 — same fixture, step task#2, operation GetWorkloadIdentityProvider, expected 200, actual 200:
  $...Result.OutboundSigners.Jwt.member: type_mismatch (same two-entry list expected, single ES384 object returned)
  $...Result.OutboundSigners.BundleEndpointUrl: resource_not_identified (expected 'https://<host>/workload-identity-provider/<ProviderId>/bundle', got 'https://127.0.0.1:36227/workload-identity-provider/AWPABGXEQES5NRCCJJWAN/trust-bundle') — host, port and ProviderId are per-run values; the servable bundle path is the requirement.

Model grounding: smithy_query query=operation for CreateWorkloadIdentityProvider / GetWorkloadIdentityProvider and query=shape for WorkloadIdentityOutboundSigners and workloadIdentityProviderSchemeType on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Causes 1-2: replay fixture iam-workload-identity-provider-none-scheme-domain-rules, steps task#4 then task#5 — iam.create_workload_identity_provider(ProviderName=<name>, Scheme='NONE') and then iam.get_workload_identity_provider(WorkloadIdentityProviderArn=<its arn>). Observe the absent Description/Tags elements and the OutboundSigners block that AWS does not return for a NONE-scheme provider.
4. Cause 3: replay fixture iam-workload-identity-provider-resource-policy-account-scope-refused, step task#7 — get_workload_identity_provider on an untagged provider; observe the missing Tags element.
5. Causes 4-5: replay fixture iam-workload-identity-provider-spiffe-lifecycle, steps task#1 then task#2 — create a provider with Scheme='SPIFFE' and a WorkloadIdentityDomain, then read it back. Observe OutboundSigners.Jwt carries a single serialized member (ES384 only) instead of one entry per supported signing algorithm, and that BundleEndpointUrl points at a '/trust-bundle' path the emulator does not serve as the provider's bundle resource.
