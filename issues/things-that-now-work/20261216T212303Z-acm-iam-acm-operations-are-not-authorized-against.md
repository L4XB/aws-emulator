Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__iam.request-certificate-key-algorithm-condition-denies-rsa-rejected acm__iam.import-certificate-tags-without-add-tags-permission-rejected acm__iam.eab-creation-without-pass-role-on-the-binding-role-rejected acm__iam.eab-role-trust-requiring-source-identity-without-if-exists-rejected acm__iam.delete-certificate-resource-tag-condition-spares-other-team-rejected
Issue-Key: acm__iam.request-certificate-key-algorithm-condition-denies-rsa-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: acm__iam.import-certificate-tags-without-add-tags-permission-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: acm__iam.eab-creation-without-pass-role-on-the-binding-role-rejected|run#20|AssertionError|raise AssertionError(f"a caller without iam:PassRole must be refused; it created {result!r}")
Issue-Key: acm__iam.eab-role-trust-requiring-source-identity-without-if-exists-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: acm__iam|DeleteCertificate|AccessDeniedException
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__iam: ACM operations are not authorized against the caller's IAM policy, and a matching aws:ResourceTag condition still denies DeleteCertificate (2 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestCertificate

## Description
Two independent root causes in how ACM calls are authorized. Both must be closed before this issue is submitted.

Cause 1 of 2: ACM calls a caller's identity-based policy does not allow are served.
AWS: recorded behavior only (documented at acm/authen-apipermissions). ACM evaluates the signing identity's policy per request and refuses what it does not allow with HTTP 400/403 AccessDeniedException whose message reads "User: <caller arn> is not authorized to perform: <action> on resource: <resource arn> because no identity-based policy allows the <action> action" — fixed text with the caller ARN, the action and the resource taken from the request and the evaluated policy. The four recordings cover: (a) RequestCertificate refused by a condition on the requested key algorithm; (b) ImportCertificate carrying Tags refused when the caller may import but not acm:AddTagsToCertificate; (c) CreateAcmeExternalAccountBinding refused when the caller lacks iam:PassRole on the binding's RoleArn; (d) the same binding refused when the role's trust policy requires sts:SourceIdentity without an IfExists qualifier and the session sets none. In every case nothing is created.
Emulator: all four calls return HTTP 200 and create the resource — the RequestCertificate returns a certificate ARN, ImportCertificate returns an ARN with the tags applied, and CreateAcmeExternalAccountBinding returns an ExternalAccountBinding naming the role. No policy, condition key or PassRole check is evaluated.
Why: a client cannot test least-privilege configuration at all: policies that must deny are silently permissive, so a deployment that fails closed on AWS succeeds here, and condition keys (key algorithm, tag-on-create) and PassRole boundaries appear to work when they are not enforced.
Fix: the authorization gate ahead of the ACM handlers (identity-policy evaluation including ACM condition keys, tag-on-create permissions, iam:PassRole and the assumed-role trust conditions).
Traces: acm__iam.request-certificate-key-algorithm-condition-denies-rsa-rejected, acm__iam.import-certificate-tags-without-add-tags-permission-rejected, acm__iam.eab-creation-without-pass-role-on-the-binding-role-rejected, acm__iam.eab-role-trust-requiring-source-identity-without-if-exists-rejected.

Cause 2 of 2: DeleteCertificate is denied even when the grant's aws:ResourceTag condition matches the certificate.
AWS: recorded behavior only (same reference). A role whose only grant is acm:DeleteCertificate on arn:aws:acm:<region>:<account>:certificate/* with Condition StringEquals aws:ResourceTag/team = blue deletes a certificate tagged team=blue (the delete succeeds and DescribeCertificate then answers ResourceNotFoundException "Could not find certificate <arn>."), refuses the certificate tagged team=red with AccessDeniedException "User: <role session arn> is not authorized to perform: acm:DeleteCertificate on resource: <arn> because no identity-based policy allows the acm:DeleteCertificate action" leaving it ISSUED, and deletes it once it is retagged team=blue.
Emulator: the matching (blue) delete is refused with that same AccessDeniedException and stays refused across retries — the resource's tags are not resolved when the condition is evaluated, so an aws:ResourceTag condition can only ever deny.
Why: tag-based access control on ACM is unusable in the allow direction: an operator's correctly-tagged resource is refused, which is the opposite outcome from AWS and cannot be worked around except by dropping the condition.
Fix: resolve the target certificate's tags into the request context (aws:ResourceTag/*) before evaluating the identity policy in the authorization gate.
Traces: acm__iam.delete-certificate-resource-tag-condition-spares-other-team-rejected.

## Evidence
Cause 1 — 'expected a refusal, the call succeeded: arn:aws:acm:<region>:<account>:certificate/<id>' (RequestCertificate under a key-algorithm condition); 'expected a refusal, the call succeeded: {CertificateArn: ..., HTTPStatusCode: 200}' (ImportCertificate with Tags and no acm:AddTagsToCertificate); 'a caller without iam:PassRole must be refused; it created {ExternalAccountBinding: {AcmeExternalAccountBindingArn: ..., RoleArn: ...}, HTTPStatusCode: 200}'; 'expected a refusal, the call succeeded: {ExternalAccountBinding: {...}, HTTPStatusCode: 200}' (role trust requiring sts:SourceIdentity).
Cause 2 — botocore.errorfactory.AccessDeniedException: An error occurred (AccessDeniedException) when calling the DeleteCertificate operation: User: arn:aws:sts::<account>:assumed-role/<role>/acm-team-delete is not authorized to perform: acm:DeleteCertificate on resource: arn:aws:acm:<region>:<account>:certificate/<id> because no identity-based policy allows the acm:DeleteCertificate action — raised for the certificate tagged team=blue, which the role's Condition StringEquals aws:ResourceTag/team=blue allows.

## Steps to Reproduce
1. Create a role whose policy denies RSA key algorithms via an ACM condition key, assume it and call RequestCertificate with KeyAlgorithm=RSA_2048 — the emulator returns a certificate ARN (cause 1a).
2. Create a role allowed acm:ImportCertificate but not acm:AddTagsToCertificate, assume it and call ImportCertificate with Tags (cause 1b).
3. Create a role for an ACME external account binding and a caller without iam:PassRole on it; call CreateAcmeExternalAccountBinding (cause 1c). Repeat with a trust policy whose Condition requires sts:SourceIdentity without IfExists and a session that sets none (cause 1d).
4. Import two certificates tagged team=blue and team=red; create a role whose only grant is acm:DeleteCertificate on certificate/* with Condition StringEquals aws:ResourceTag/team=blue; assume it and DeleteCertificate the blue one — it is refused AccessDeniedException (cause 2).
