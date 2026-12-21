Issue-Source: trace-sweep-divergence
Issue-Trace: sts-trust-bundles-account-provider-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-trust-bundles-account-provider-lifecycle
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.Description
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.BundleEndpointUrl
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.Jwt.member[*]
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.OidcIssuerUri
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.Tags
Issue-Key: iam|GetWorkloadIdentityProvider|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 281e27da7215eb5cfdf4801d8486b14a79a71adc

# iam workload identity provider reads diverge: CreateWorkloadIdentityProvider omits the IAM-created JWT outbound signers and the Description/Tags elements, and the not-found refusal is emulator-worded

> _Note: this issue was identified against the code base at commit `281e27da7215eb5cfdf4801d8486b14a79a71adc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityProvider

## Description
Two net-new causes in the iam emulator's workload-identity-provider surface. Both replay with the right HTTP status; what diverges is the content of the response body — the provider representation a successful create reports, and the sentence the not-found refusal carries. Both must be closed.

Cause 1 of 2: CreateWorkloadIdentityProvider's response omits the outbound signing material IAM creates with the provider, and omits the Description and Tags elements.
AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json) — CreateWorkloadIdentityProvider output carries Arn, ResourceScope, ProviderName, ProviderId, Description, Scheme, WorkloadIdentityDomain, OutboundSigners (WorkloadIdentityOutboundSigners), Tags and CreateDate. WorkloadIdentityOutboundSigners.Jwt targets workloadIdentityJwtOutboundSignerListType (@length 0..10) and is documented as "The provider's JSON Web Token (JWT) outbound signers, one for each supported signing algorithm, created with the provider"; WorkloadIdentityJwtOutboundSignerDetail is documented "IAM creates these keys with the provider and rotates them on its own schedule... Every key reported is signing", and carries SigningAlgorithm (workloadIdentitySignerAlgorithmType, pattern ^[A-Z0-9_]+$), Configuration.KeyAlgorithm (required, same type) and StartSigningTime (dateType, "when the provider was created... with no propagation wait"). So a provider created with Scheme=SPIFFE reports at least one JWT signer immediately, each entry naming the JWS algorithm it signs under (the recording carries SigningAlgorithm RS256 with Configuration.KeyAlgorithm RSA_2048 and a StartSigningTime), and the response also carries the Description element (empty when the request supplied none) and the Tags element (empty when none were attached) rather than dropping them. The concrete algorithm names, the timestamp and the generated ids are values of one run; the requirement is that the Jwt list is non-empty for a freshly created provider, that each entry carries SigningAlgorithm + Configuration.KeyAlgorithm + StartSigningTime, and that Description and Tags are serialized even when empty.
Emulator: the create answers 200 and the scalar identity members replay, but $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.Jwt.member[0] is missing (the JWT signer list is empty/absent), $...Result.Description is missing where an empty element is expected, and $...Result.Tags is missing likewise. Its OutboundSigners.OidcIssuerUri and BundleEndpointUrl are also reported as shape divergences: they are emitted as 'https://127.0.0.1:40053/workload-identity-provider/<ProviderId>' and '.../trust-bundle' — an IP-literal-and-port data-listener address rather than the per-provider https issuer/bundle URI form IAM publishes for the trust domain. The host and port themselves vary per environment and are not a requirement; the URI FORM (and the fact that it must be the OIDC discovery root whose JWKS lists the Jwt signers above) is.
Why: a SPIFFE/OIDC relying party drives the whole feature off this response — it reads OutboundSigners.Jwt to learn which algorithms the provider signs under and OidcIssuerUri to fetch the JWKS and validate JWT SVIDs. With an empty Jwt list there is no signing key to discover, so no issued credential can be verified; and a client that reads back Description/Tags (console, IaC drift detection, tag-based tooling) sees absent members where AWS returns present-but-empty ones and reports spurious drift.
Fix: the CreateWorkloadIdentityProvider handler and its response serializer in the IAM service crate (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/) plus the provider record in that crate's state — create the JWT outbound signer(s) alongside the provider and persist them, serialize Description and Tags unconditionally, and derive the issuer/bundle URIs from the provider's published endpoint form rather than the raw listener socket.
Traces: sts-trust-bundles-account-provider-lifecycle#task#1 (verdict: mismatch, status 200 on both sides).

Cause 2 of 2: GetWorkloadIdentityProvider's NoSuchEntity refusal for a deleted/absent provider is worded by the emulator instead of by IAM.
AWS: Smithy GetWorkloadIdentityProvider errors include NoSuchEntityException (errorKind client, httpError 404, awsQueryError code NoSuchEntity/404); input WorkloadIdentityProviderArn is required (arnType @length 20..2048). The model does not carry message text, so the sentence is recorded behavior only: IAM words this refusal as the fixed text "The Workload Identity Provider with name " + <ProviderName> + " cannot be found." — the only variable part is the provider NAME (the trailing name component of the ARN asked for), and the entity is named "Workload Identity Provider". The same wording is independently attested by open issue 20261220T162013Z-iam-createworkloadidentityprovider-duplicate-trust-domain-refusal-says-provider.md.
Emulator: status 404 and Error.Code are right, but $.ErrorResponse.Error.Message is the emulator's own sentence — "Workload identity provider not found for arn <full arn>": different fixed text, the entity spelled in lower case, no trailing period, and the whole ARN interpolated where AWS names only the provider name.
Why: the message is a requirement of the error class; clients, CLI test suites and operator runbooks that match IAM's per-entity NoSuchEntity sentences do not recognise this refusal, and a lifecycle test that asserts the provider is gone by its message fails against the emulator while passing against AWS.
Fix: the GetWorkloadIdentityProvider handler's not-found path in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — format the NoSuchEntity message from AWS's template, interpolating the provider name parsed out of the requested ARN.
Traces: sts-trust-bundles-account-provider-lifecycle#task#6 (verdict: mismatch, status 404 on both sides).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 76 fixtures, 300 steps, 251 passed, 49 mismatched, score 83.7%. Both clusters below are reported with owned_by empty (no open issue carries their replay key).

Cause 1 — fixture sts-trust-bundles-account-provider-lifecycle, step task#1, service iam, operation CreateWorkloadIdentityProvider, expected status 200, actual status 200:
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.Jwt.member[0]: missing (expected {'SigningAlgorithm': 'RS256', 'Configuration': {'KeyAlgorithm': 'RSA_2048'}, 'StartSigningTime': '<shaped-not-asserted>'}, got None)
  $...Result.Description: missing (expected '', got None)
  $...Result.Tags: missing (expected '', got None)
  $...Result.OutboundSigners.OidcIssuerUri: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:40053/workload-identity-provider/AWPABGXEQES5NRCCJJWAN')
  $...Result.OutboundSigners.BundleEndpointUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:40053/workload-identity-provider/AWPABGXEQES5NRCCJJWAN/trust-bundle')
  (the signer algorithm names, the generated ProviderId and the StartSigningTime instant are one run's values; the requirement is a non-empty Jwt list whose entries carry SigningAlgorithm, Configuration.KeyAlgorithm and StartSigningTime, present-but-empty Description and Tags elements, and issuer/bundle URIs in the provider's published https form.)

Cause 2 — fixture sts-trust-bundles-account-provider-lifecycle, step task#6, service iam, operation GetWorkloadIdentityProvider, expected status 404, actual status 404:
  $.ErrorResponse.Error.Message: value_mismatch
    expected 'The Workload Identity Provider with name sim2real-probe-sts-wip-d65a8f3b cannot be found.'
    got      'Workload identity provider not found for arn arn:aws:iam::000000000000:workload-identity-provider/sim2real-probe-sts-wip-d65a8f3b'
  Fixed text (requirement): 'The Workload Identity Provider with name ' ... ' cannot be found.'; variable part: the provider name from the requested ARN (here sim2real-probe-sts-wip-d65a8f3b, a per-run generated name that is not part of the requirement).

Model grounding: smithy_query query=operation on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json for CreateWorkloadIdentityProvider / GetWorkloadIdentityProvider, and query=shape for WorkloadIdentityOutboundSigners, WorkloadIdentityJwtOutboundSignerDetail, WorkloadIdentityJwtSignerConfiguration and workloadIdentityJwtOutboundSignerListType.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture sts-trust-bundles-account-provider-lifecycle, step task#1 — iam.create_workload_identity_provider(ProviderName=<name>, Scheme="SPIFFE", WorkloadIdentityDomain=<domain>, ResourceScope="ACCOUNT"). Observe that OutboundSigners.Jwt carries no member, and that the Description and Tags elements are absent from the result; observe OidcIssuerUri/BundleEndpointUrl built from the raw listener socket.
4. Cause 2: continue the same fixture to step task#6 — delete the provider, then iam.get_workload_identity_provider(WorkloadIdentityProviderArn=<its arn>). The status (404) and code (NoSuchEntity) are right; compare Error.Message against 'The Workload Identity Provider with name <ProviderName> cannot be found.' and observe the emulator's 'Workload identity provider not found for arn <arn>'.
