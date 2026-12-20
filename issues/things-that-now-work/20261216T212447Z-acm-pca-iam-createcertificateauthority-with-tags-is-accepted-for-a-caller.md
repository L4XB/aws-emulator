Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__iam.tags-on-create-without-tag-certificate-authority-grant-denied
Issue-Key: acm-pca__iam.tags-on-create-without-tag-certificate-authority-grant-denied|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# CreateCertificateAuthority with Tags is accepted for a caller without acm-pca:TagCertificateAuthority

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
Cause 1 of 1: the tag-on-create authorization check is not performed.
AWS:      Recorded behavior only (the Smithy model declares no authorization error on CreateCertificateAuthority; the rule is the documented tag-on-create one: creating a CA with Tags requires both acm-pca:CreateCertificateAuthority and acm-pca:TagCertificateAuthority). A caller whose identity policy allows CreateCertificateAuthority but NOT acm-pca:TagCertificateAuthority is refused with HTTP 400 and Error.Code 'AccessDeniedException'; the message follows IAM's standard deny template - fixed text 'User: ' + the caller's ARN + ' is not authorized to perform: acm-pca:TagCertificateAuthority on resource: ' + the resource ARN, ending in ':certificate-authority/* because no identity-based policy allows the acm-pca:TagCertificateAuthority action'. The caller ARN and resource ARN are the variable parts, taken from the signing identity and the request; the action name and the surrounding text are fixed. No CA is created. The same request by a principal that DOES hold the tag grant succeeds and the CA carries the requested tags.
Emulator: the request from the ungranted principal returns HTTP 200 with a CertificateAuthorityArn, creating a tagged CA.
Why:      Authorization is silently bypassed: a client validating its least-privilege policies against the emulator concludes that a principal without the tag grant may create tagged CAs, and sees no AccessDeniedException to handle; the test of the tag-on-create permission boundary always passes.
Fix:      The identity-policy authorization of the CreateCertificateAuthority handler in the acm-pca service - the request-level acm-pca:TagCertificateAuthority check when Tags is present - and the AccessDeniedException message it renders.
Traces:   acm-pca__iam.tags-on-create-without-tag-certificate-authority-grant-denied

## Evidence
Expected: Error.Code 'AccessDeniedException' with a message starting 'User: ' and ending ':certificate-authority/* because no identity-based policy allows the acm-pca:TagCertificateAuthority action', and no CA left behind.
Actual: {'CertificateAuthorityArn': 'arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} - the call succeeded (AssertionError: expected the call to be refused, but it succeeded).

## Steps to Reproduce
1. Create an IAM user with an identity policy allowing acm-pca:CreateCertificateAuthority but not acm-pca:TagCertificateAuthority; create a second, otherwise identical user that also holds acm-pca:TagCertificateAuthority.
2. As the first user, call CreateCertificateAuthority with a Tags list - expect AccessDeniedException naming acm-pca:TagCertificateAuthority; the emulator returns 200.
3. As the second user, the identical request succeeds and the CA carries the tags.
Replay: acm-pca__iam.tags-on-create-without-tag-certificate-authority-grant-denied
