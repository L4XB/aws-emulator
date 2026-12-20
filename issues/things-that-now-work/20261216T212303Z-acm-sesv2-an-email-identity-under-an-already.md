Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__sesv2.acm-delete-attached-smime-certificate-rejected acm__sesv2.imported-smime-certificate-activates-on-verified-identity
Issue-Key: acm__sesv2.acm-delete-attached-smime-certificate-rejected|run#8|AssertionError|assert verified["VerifiedForSendingStatus"] is True, (
Issue-Key: acm__sesv2.imported-smime-certificate-activates-on-verified-identity|run#8|AssertionError|assert verified["VerifiedForSendingStatus"] is True, (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__sesv2: an email identity under an already-verified domain stays PENDING instead of being verified for sending

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEmailIdentity

## Description
Cause 1 of 1: CreateEmailIdentity for an address whose domain is already verified leaves the identity unverified.
AWS: recorded behavior only. When the account already holds a domain identity with VerificationStatus SUCCESS, CreateEmailIdentity for <local>@<that domain> yields an identity that GetEmailIdentity reports with VerifiedForSendingStatus true (VerificationStatus SUCCESS) — the address inherits the domain's verification; no per-address verification step exists.
Emulator: GetEmailIdentity reports VerificationStatus 'PENDING' and VerifiedForSendingStatus false, so the address is never usable for sending and every flow that needs a verified identity stops at its first assertion. Both recordings then go on to exercise the ACM/SES S/MIME pairing (AssociateEmailIdentityCertificate, the ACM DeleteCertificate refusal while the identity holds the certificate, and its release) — none of that is reachable.
Why: a client that creates an address under its verified domain cannot send from it and cannot attach an S/MIME certificate to it, although AWS requires no further action; and the ACM in-use protection for an attached S/MIME certificate is never exercised.
Fix: the identity-verification derivation in the sesv2 CreateEmailIdentity handler/state — an email-address identity under a SUCCESS domain identity must be created verified.
Traces: acm__sesv2.acm-delete-attached-smime-certificate-rejected, acm__sesv2.imported-smime-certificate-activates-on-verified-identity.

## Evidence
AssertionError: an address under the verified domain is not verified for sending: 'PENDING' — GetEmailIdentity(EmailIdentity='<local>@<verified-domain>') returned VerifiedForSendingStatus false / VerificationStatus 'PENDING' immediately after CreateEmailIdentity, while GetEmailIdentity(EmailIdentity='<verified-domain>') reports VerificationStatus 'SUCCESS'. Expected VerifiedForSendingStatus true.

## Steps to Reproduce
1. Use (or create) a domain identity whose GetEmailIdentity VerificationStatus is SUCCESS.
2. CreateEmailIdentity(EmailIdentity='<unique-local>@<that domain>').
3. GetEmailIdentity on that address — the emulator reports VerificationStatus 'PENDING' and VerifiedForSendingStatus false; AWS reports SUCCESS / true.
4. (Blocked follow-on) ImportCertificate an S/MIME certificate whose SAN is that address, AssociateEmailIdentityCertificate, then acm DeleteCertificate and expect ResourceInUseException until the identity releases it.
