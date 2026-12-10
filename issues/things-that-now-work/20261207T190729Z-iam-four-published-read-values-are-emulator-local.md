Issue-Source: trace-sweep-divergence
Issue-Trace: iam-add-client-id-to-openid-connect-provider
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-add-client-id-to-openid-connect-provider iam-err-malformed-policy-trust-policy iam-malformed-principal-syntax-create-role iam-identity-providers-saml-and-oidc-batch6 iam-service-linked-role-supported-services
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetOpenIDConnectProvider|2xx->2xx|$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Issue-Key: iam|GetRole|2xx->2xx|$.GetRoleResponse.GetRoleResult.Role.AssumeRolePolicyDocument
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Key: iam|CreateServiceLinkedRole|2xx->2xx|$.CreateServiceLinkedRoleResponse.CreateServiceLinkedRoleResult.Role.AssumeRolePolicyDocument
Issue-Related: 20261128T135955Z-iam-getrole-read-path-a-nonexistent-role-answers.md
Issue-Commit: 680989c451fa8065a583fddcbe2b9e461ddc94bd

# iam: four published read values are emulator-local instead of AWS's — OIDC provider Url, SAML provider UUID, Role projection, service-linked-role trust document

> _Note: this issue was identified against the code base at commit `680989c451fa8065a583fddcbe2b9e461ddc94bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
Four independent net-new causes in the IAM crate's READ projections. Each call answers HTTP 200 with a well-formed body; what diverges is a published value, which the emulator composes from its own environment or its own generator instead of from the registered request/state as AWS does. The replay reports all four clusters with an EMPTY owned_by, so no open issue carries their replay keys.

=== Cause 1 of 4: GetOpenIDConnectProvider.Url is the emulator's own listener authority, not the registered issuer ===
AWS: Smithy (com.amazonaws.iam#AWSIdentityManagementV20100508) GetOpenIDConnectProvider output Url -> OpenIDConnectProviderUrlType (@length 1..255), documented as the URL that the IAM OIDC provider resource object is associated with. That value is the issuer URL supplied to CreateOpenIDConnectProvider, stored scheme-stripped (AWS removes the leading 'https://' and keeps host plus path), and it is read back unchanged for the life of the provider; it is never derived from the endpoint the caller reached. The recording shows the registered Cognito issuer read back as '<cognito-idp-host>/<user-pool-id>'.
Emulator: the provider Url is served with the emulator's own data-listener authority substituted for the registered issuer host, keeping only the path segment — the recorded step reads back '<emulator-host>:<port>/<user-pool-id>' where the registered issuer host belongs. The host:port in any one run is an environment value and is not itself the requirement; the defect is that the host is taken from the emulator's listener at read time instead of from the stored issuer.
Why: the Url is the issuer a relying party matches the 'iss' claim of a presented OIDC token against, and it is the identity a role trust policy references via the provider ARN. A client that reads it back gets an issuer that no token can ever carry, so federation setup verification, drift detection against an IaC-declared issuer, and any "does this provider point at my IdP" check all fail against a provider that was registered correctly.
Fix: the GetOpenIDConnectProvider handler's output projection (and the state it reads) in the IAM crate — the Url member must echo the host and path of the issuer URL recorded by CreateOpenIDConnectProvider, scheme-stripped, and must never be composed from the request's Host header or the listener address. AddClientIDToOpenIDConnectProvider must not rewrite it either: the divergence is observed on the read that follows that mutation.
Related but NOT covering: 20261206T134638Z-iam-getopenidconnectprovider-reports-the-emulator-s-own-endpoint.md states this same fault, but the replay reports this cluster unowned (owned_by empty), so that issue does not carry this fixture step's replay key and a fixer replaying it never exercises iam-add-client-id-to-openid-connect-provider#task#4.
Traces: iam-add-client-id-to-openid-connect-provider#task#4.

=== Cause 2 of 4: GetSAMLProvider.SAMLProviderUUID is minted outside the published id form ===
AWS: Smithy GetSAMLProvider output SAMLProviderUUID -> privateKeyIdType (@length 22..64, @pattern ^[A-Z0-9]+$). Recorded behavior only for the exact form: the recording asserts this member by SHAPE rather than by literal value ('<shaped-not-asserted>'), i.e. AWS mints the id and the contract is the id's form, stable for the provider's lifetime.
Emulator: the value served for the provider created in this fixture fails that shape assertion — the crate mints a 32-character uppercase base32-style token from its own generator (observed form: 32 chars drawn from A-Z/2-7) rather than an id of the form AWS mints. Hypothesis: the recorded form is the shorter id at the low end of privateKeyIdType's 22..64 range, which is what AWS publishes for a SAML provider; the emulator's generator is not parameterised to it. The specific token in any one run is a per-run value and is not the requirement — the FORM is.
Why: SAMLProviderUUID is a published, stable identifier clients persist and compare (it appears in federation audit records and is used to correlate a provider across reads). An id outside AWS's form breaks consumers that validate it before storing it, and any client that round-trips it through a field sized for AWS's id truncates it.
Fix: the SAML-provider id generator in the IAM crate's state (the mint path used by CreateSAMLProvider, read back by GetSAMLProvider/ListSAMLProviders) — it must produce an id in the form AWS publishes, within privateKeyIdType's constraints, and must keep it stable across reads of the same provider.
Traces: iam-identity-providers-saml-and-oidc-batch6#task#3.

=== Cause 3 of 4: GetRole's Role projection drops Description and republishes a trust document AWS would never have stored ===
AWS: Smithy GetRole output Role -> Role (required). Role$Description -> roleDescriptionType — when CreateRole was given a Description, GetRole returns it; the member is absent only when the role has none. Role$AssumeRolePolicyDocument -> policyDocumentType, the URL-encoded trust policy; because AWS refuses a trust policy carrying a prohibited element at CreateRole/UpdateAssumeRolePolicy time (MalformedPolicyDocument, 'Has prohibited field Resource'), no stored role can ever read back a trust document containing a 'Resource' element.
Emulator: the read of the role created in this fixture answers 200 but (a) omits Role.Description entirely although the role was created with one ('sim2real probe' in the recording — the Description value is taken from the request, the requirement is that whatever was supplied is read back), and (b) returns an AssumeRolePolicyDocument whose decoded JSON still carries the "Resource":"*" element, because the malformed trust policy was accepted at create time. The cluster also reports a RoleId difference, which is a cascade of the accepted create (the fixture's captured role id never bound) and a per-run minted value — it is NOT part of this requirement and should not be "fixed" by pinning an id.
Why: Description is the human label every console, inventory and IaC drift check reads back, so dropping it makes a correctly created role look undescribed and makes a declared-vs-actual comparison fail forever. A trust document that retains a prohibited element means a client that reads, edits and re-submits the policy carries the invalid element back into the next UpdateAssumeRolePolicy, and any validator run against the read document reports the role as non-compliant.
Fix: the GetRole handler's Role projection in the IAM crate must include Description whenever the stored role has one. The trust-document half of this cluster is the read-side manifestation of the acceptance defect already filed as 20261029T184359Z-iam-malformed-iam-policy-documents-are-accepted-instead-of.md (which owns the CreateRole/UpdateAssumeRolePolicy clusters of this same fixture); this cluster stays open until the read also stops publishing such a document — i.e. until the trust-policy validation refuses it on the way in. Related but NOT covering: 20261128T135955Z-iam-getrole-read-path-a-nonexistent-role-answers.md names the dropped Description for a different step and does not carry this cluster's replay key (owned_by is empty here).
Traces: iam-err-malformed-policy-trust-policy#task#8 (also iam-malformed-principal-syntax-create-role#task#5 in the same cluster).

=== Cause 4 of 4: CreateServiceLinkedRole publishes a trust document whose structure is not the one AWS generates ===
AWS: Smithy CreateServiceLinkedRole input AWSServiceName (groupNameType, required, @length 1..128, @pattern ^[\w+=,.@-]+$); output Role, whose Role$AssumeRolePolicyDocument -> policyDocumentType is URL-encoded. For a service-linked role the trust policy is composed by AWS, not by the caller, and the recorded document decodes to: {"Version": "2012-10-17", "Statement": [{"Action": ["sts:AssumeRole"], "Effect": "Allow", "Principal": {"Service": ["<service-principal>"]}}]} — Action and Principal.Service are JSON ARRAYS, the statement members are ordered Action, Effect, Principal, and the document is serialized with a space after each ':' and ','. The service principal is the AWSServiceName from the request; everything else is fixed text.
Emulator: the created role's document decodes to {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"<service-principal>"},"Action":"sts:AssumeRole"}]} — Action and Principal.Service are scalar strings rather than single-element arrays, the statement member order is Effect, Principal, Action, and the separators are compact. It is the crate's generic trust-policy builder, not the service-linked-role form AWS publishes.
Why: callers parse this document. Code that reads Statement[0].Action or Principal.Service as a list (the form AWS always emits for a service-linked role) gets a bare string and either throws or iterates the characters; drift detection that compares the stored document against the AWS-generated SLR trust policy reports a change on every read and tries to "correct" a document that is only modifiable by AWS.
Fix: the CreateServiceLinkedRole handler's trust-policy construction and its serializer in the IAM crate — emit AWS's service-linked-role trust policy shape (Action and Principal.Service as single-element arrays, the member order above, spaced separators) with the service principal copied from AWSServiceName, and store that document so GetRole/ListRoles read back the same bytes. Related but NOT covering: 20261207T164916Z-iam-2-net-new-causes-the-policy-simulator.md covers CreateServiceLinkedRole's AWSServiceName VALIDATION answering an unmodelled AccessDenied; it says nothing about the trust document a served create publishes.
Traces: iam-service-linked-role-supported-services#task#2.

All four causes must be closed before this issue is submitted; each is a separate replay cluster with its own fixture step.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (steps_total 1836, steps_passed 1788, steps_mismatched 37, 19 divergence clusters). All four clusters: verdict=mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty.

Cause 1 - fixture iam-add-client-id-to-openid-connect-provider, step task#4, divergence_key service=iam|GetOpenIDConnectProvider|status=200->200|keys=$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url:
  expected 'cognito-idp.us-west-2.amazonaws.com/us-west-2_71d7f2908'
  got      '127.0.0.1:33819/us-west-2_71d7f2908'
  The path segment is preserved and only the authority is replaced, and the replacement is exactly the emulator's own data listener (the replay reports the listener at 127.0.0.1:36655 for this run; the recorded port here is the one the provider read observed). Requirement: the registered issuer's host, scheme-stripped — not any particular host literal.

Cause 2 - fixture iam-identity-providers-saml-and-oidc-batch6, step task#3, divergence_key service=iam|GetSAMLProvider|status=200->200|keys=$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID:
  expected '<shaped-not-asserted>' (the recording asserts the member by shape)
  got      '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI' (32 chars, A-Z/2-7)
  Smithy: SAMLProviderUUID -> privateKeyIdType, @length 22..64, @pattern ^[A-Z0-9]+$. The served token satisfies that pattern, so the shape the recording holds is narrower than the model's constraint; the served value is rejected by it.

Cause 3 - fixture iam-err-malformed-policy-trust-policy, step task#8 (cluster also covers iam-malformed-principal-syntax-create-role#task#5), divergence_key service=iam|GetRole|status=200->200:
  $.GetRoleResponse.GetRoleResult.Role.Description: missing (expected 'sim2real probe', got None)
  $.GetRoleResponse.GetRoleResult.Role.AssumeRolePolicyDocument: expected the URL-encoded document {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}; got the same document with ,"Resource":"*" appended inside the statement (%2C%22Resource%22%3A%22%2A%22)
  $.GetRoleResponse.GetRoleResult.Role.RoleId: expected the fixture-captured id, got 'AROABGXEQES5NRCCJJWAN' - a per-run minted value and a cascade of the accepted malformed create; not part of the requirement.
  Upstream, already filed and OWNED by 20261029T184359Z: the same fixture's CreateRole task#2 answers 200 where AWS answers 400 MalformedPolicyDocument 'AssumeRole policy may only specify STS AssumeRole actions.', task#3 answers 409 EntityAlreadyExists where AWS answers 400 MalformedPolicyDocument 'Has prohibited field Resource', and UpdateAssumeRolePolicy task#7 answers 200 where AWS answers 400 MalformedPolicyDocument 'Has prohibited field Resource'.

Cause 4 - fixture iam-service-linked-role-supported-services, step task#2, divergence_key service=iam|CreateServiceLinkedRole|status=200->200|keys=$.CreateServiceLinkedRoleResponse.CreateServiceLinkedRoleResult.Role.AssumeRolePolicyDocument:
  expected (URL-decoded) {"Version": "2012-10-17", "Statement": [{"Action": ["sts:AssumeRole"], "Effect": "Allow", "Principal": {"Service": ["autoscaling.amazonaws.com"]}}]}
  got      (URL-decoded) {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"autoscaling.amazonaws.com"},"Action":"sts:AssumeRole"}]}
  Differences: Action is a scalar instead of a single-element array; Principal.Service is a scalar instead of a single-element array; statement member order differs; separators are compact instead of spaced. 'autoscaling.amazonaws.com' is the AWSServiceName from the request - the variable part; the array structure, member order and separators are the fixed form.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from this checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture iam-add-client-id-to-openid-connect-provider through task#4 - CreateOpenIDConnectProvider with an issuer URL, AddClientIDToOpenIDConnectProvider, then GetOpenIDConnectProvider for the provider ARN. Read Url: it carries the emulator's listener authority plus the issuer's path instead of the registered issuer host plus path.
4. Cause 2: replay fixture iam-identity-providers-saml-and-oidc-batch6 through task#3 - CreateSAMLProvider then GetSAMLProvider. Read SAMLProviderUUID: the minted 32-character A-Z/2-7 token is outside the id form AWS publishes (privateKeyIdType, @length 22..64, ^[A-Z0-9]+$).
5. Cause 3: replay fixture iam-err-malformed-policy-trust-policy through task#8 - then GetRole for the role. Role.Description is absent although the role was created with one, and Role.AssumeRolePolicyDocument still decodes to a statement containing "Resource":"*".
6. Cause 4: replay fixture iam-service-linked-role-supported-services through task#2 - CreateServiceLinkedRole with AWSServiceName=autoscaling.amazonaws.com. URL-decode Role.AssumeRolePolicyDocument and compare it to AWS's service-linked-role trust policy: Action and Principal.Service must be single-element arrays, members ordered Action/Effect/Principal, separators spaced.
7. Re-replay all four steps: a fix to one projection leaves the other three diverging.
