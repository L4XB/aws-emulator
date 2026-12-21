Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__sesv2.acm-delete-attached-smime-certificate-rejected acm__sesv2.imported-smime-certificate-activates-on-verified-identity
Issue-Key: acm__sesv2.acm-delete-attached-smime-certificate-rejected|run#23|AssertionError|assert len(in_use) == 1 and re.fullmatch(rf"{re.escape(ses_prefix)}[0-9a-f]{{16}}/[0-9]+", in_use[0]), (
Issue-Key: acm__sesv2.imported-smime-certificate-activates-on-verified-identity|run#27|AssertionError|assert len(in_use) == 1 and re.fullmatch(rf"{re.escape(ses_prefix)}[0-9a-f]{{16}}/[0-9]+", in_use[0]), (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 9147a80a60b77a98757ca8bc6249a45eb897bd14

# acm__sesv2: ACM DescribeCertificate InUseBy names an SES S/MIME holder by its email address, not by the SES identity resource ARN

> _Note: this issue was identified against the code base at commit `9147a80a60b77a98757ca8bc6249a45eb897bd14`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: the ARN form ACM publishes in `CertificateDetail$InUseBy` for an email identity that holds an S/MIME certificate association is the address-spelled identity ARN instead of the SES identity *resource* ARN. Failing check ids: acm__sesv2.acm-delete-attached-smime-certificate-rejected, acm__sesv2.imported-smime-certificate-activates-on-verified-identity.

AWS: Smithy (services/service-com-amazonaws-acm-certificatemanager): CertificateDetail$InUseBy is documented as "A list of ARNs for the Amazon Web Services resources that are using the certificate. A certificate can be used by multiple Amazon Web Services resources." The model constrains only that each entry is an ARN, so the exact resource form is recorded behavior only: when an SESv2 email identity holds the certificate (AssociateEmailIdentityCertificate), ACM lists exactly ONE entry and that entry names the SES identity RESOURCE, whose ARN resource part is `identity/<16 lowercase hex characters>/<decimal sequence>` — i.e. `arn:<partition>:ses:<region>:<account-id>:identity/<hex16>/<n>`. The fixed text of the template is `arn:`, `:ses:`, `:identity/` and the `/` separator; the partition, Region and account id come from the caller's context and the hex id and sequence are the SES-internal identity resource id, NOT the email address the request spelled. AWS deliberately does not echo the address here: the holder is identified by an opaque resource id.

Emulator: `DescribeCertificate` returns InUseBy with a single entry of the form `arn:aws:ses:<region>:<account-id>:identity/<local-part>@<domain>` — the email address itself in the resource part. The count (1) is right; only the resource form diverges, so both checks reach the InUseBy assertion and fail with `AssertionError: ACM InUseBy while attached lists 1 user(s); expected one SES identity resource of this account and Region`.

Why: a client that reads InUseBy to discover which SES resource is holding a certificate — to call back into SES, to correlate the holder against the identity resource ARN SES itself reports, or to match `identity/<hex>/<n>` before releasing the certificate — gets an ARN whose resource part resolves to no SES identity resource. Address-shaped resource parts also leak the mailbox into ACM's response, which AWS does not do, so anything that treats InUseBy entries as opaque resource ids (tag/ARN parsers, cleanup automation that splits on `/`) mis-parses or mis-routes.

Fix: belongs in the SESv2 state that publishes into the shared certificate-association directory, not in ACM's serializer — ACM renders whatever key the directory carries. The SESv2 side keys that directory by the address-spelled identity ARN; it must register the SES identity RESOURCE ARN (`identity/<hex16>/<sequence>`) minted for the identity record instead, and ACM's DescribeCertificate then reports the correct form unchanged. The SES identity resource id has to be minted and persisted on the identity record so the same value is reported stably across reads and across the refused delete.

## Evidence
Both failing checks assert, after the association reaches ACTIVE:

    ses_prefix = f"arn:{partition}:ses:{ctx.region}:{ctx.account}:identity/"
    assert len(in_use) == 1 and re.fullmatch(rf"{re.escape(ses_prefix)}[0-9a-f]{{16}}/[0-9]+", in_use[0])

Expected (AWS): InUseBy == [ "arn:<partition>:ses:<region>:<account-id>:identity/<16 hex>/<decimal>" ] — one SES identity resource of this account and Region.
Actual (emulator): InUseBy == [ "arn:aws:ses:<region>:<account-id>:identity/<address>@<domain>" ] — one entry, but the resource part is the email address, so the fullmatch fails.
Result: AssertionError: "ACM InUseBy while attached lists 1 user(s); expected one SES identity resource of this account and Region" (identical message and identical assertion line in both checks).

Source of the diverging value in the checkout:
- services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/associate_email_identity_certificate.rs:292 calls `crate::state::record_certificate_consumer(&*self.engine, &region, record, now)`.
- services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/identity_certificates.rs:229-244 (`record_certificate_consumer_set`) keys the shared `CertificateAssociationDirectory` by `super::identity_arn(region, identity)`.
- services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state.rs:1188 defines `identity_arn` as `arn:aws:ses:<region>:<account>:identity/<identity>`, i.e. the address.
ACM's DescribeCertificate then reports that directory key verbatim as the InUseBy entry.

No open issue covers this: a keyword search for "InUseBy" returns nothing, and the open sesv2 issues concern sending, DKIM, dedicated IPs, configuration sets and event destinations, none of which touch the certificate-association directory's ARN form.

## Steps to Reproduce
1. Boot the emulator and pick the account's verified sending domain (the public hosted zone tagged sim2real-infra-dns-baseline).
2. sesv2 CreateEmailIdentity for an address under that domain; confirm GetEmailIdentity reports VerifiedForSendingStatus true.
3. acm ImportCertificate with a self-signed RSA-2048 S/MIME certificate whose SAN is that address and whose Extended Key Usage is emailProtection; keep the returned CertificateArn.
4. sesv2 AssociateEmailIdentityCertificate(EmailIdentity=<address>, CertificateArn=<arn>) and poll ListEmailIdentityCertificates until the single association reads Status ACTIVE.
5. acm DescribeCertificate(CertificateArn=<arn>) and read Certificate.InUseBy.
6. Observe the single entry is `arn:aws:ses:<region>:<account>:identity/<address>` rather than `arn:<partition>:ses:<region>:<account>:identity/<16 hex>/<decimal>`.

Replay: behavioral checks acm__sesv2.acm-delete-attached-smime-certificate-rejected and acm__sesv2.imported-smime-certificate-activates-on-verified-identity.
