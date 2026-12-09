Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__kms.certificate-behind-a-private-custom-domain-cannot-be-deleted-rejected acm__apigateway__kms.private-custom-domain-holds-a-decrypt-only-tls-grant-until-deleted acm__apigateway__kms.regional-domain-holds-aws-acm-key-grant-and-certificate-delete-rejected-while-in-use
Issue-Key: acm__apigateway__kms.certificate-behind-a-private-custom-domain-cannot-be-deleted-rejected|run#17|AssertionError|assert domain["domainNameArn"] == own_arn, (
Issue-Key: acm__apigateway__kms.private-custom-domain-holds-a-decrypt-only-tls-grant-until-deleted|run#22|AssertionError|assert domain_arn == arn_shape, (
Issue-Key: acm__apigateway__kms.regional-domain-holds-aws-acm-key-grant-and-certificate-delete-rejected-while-in-use|_poll#18|Timeout|time.sleep(2)
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# acm__apigateway__kms: 2 causes — domainNameArn omits the account id, and a custom domain's certificate gets no aws/acm Decrypt grant (and is never listed InUseBy)

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomainName

## Description
Two net-new root causes, both in the API Gateway custom-domain-name surface and both observed through the ACM/KMS side of the interaction.

Cause 1 of 2: CreateDomainName/GetDomainName publish a `domainNameArn` whose account field is EMPTY.
AWS: Smithy — CreateDomainName (POST /domainnames, 201) returns the `DomainName` shape whose member `domainNameArn` is documented "The ARN of the domain name." AWS words that ARN with the owning account in it: `arn:aws:apigateway:<region>:<account>:/domainnames/<domainName>+<domainNameId>` for a private custom domain name — it is the identity a CreateDomainNameAccessAssociation names a domain name by, and the value ACM reports in `DescribeCertificate.Certificate.InUseBy`. The fixed text is `arn:aws:apigateway:` + region + `:` + account + `:/domainnames/`; the variable parts are the region, the caller's account id, the requested `domainName` and the assigned `domainNameId`, joined by `+`.
Emulator: the account field is left blank — the record is built by `crate::state::domain_name_arn` -> `tagged_resource_arn` -> `service_arn`, which formats `arn:aws:apigateway:{region}::{resource_path}` (an empty account, the tagging-ARN form API Gateway uses for `/restapis/...`). The two checks below assert `domain["domainNameArn"] == f"arn:aws:apigateway:{region}:{account}:/domainnames/{host}+{domain_id}"` and fail with "domainNameArn is not arn:aws:apigateway:<region>:<account>:/domainnames/<name>+<id>".
Why: a client cannot round-trip the value. The ARN is the handle used to create a domain-name access association and the string ACM publishes in `InUseBy`; an ARN with no account does not identify the domain name's owner, so any consumer that parses the account out of it, or compares the published ARN to one it composed itself, diverges.
Fix: the ARN composition the custom-domain record is stored with — the domain-name ARN helper in this service's state must write the request's account id, separately from the account-less tagging ARN used for `/restapis/...`, `/apikeys/...` and friends.
Traces: acm__apigateway__kms.certificate-behind-a-private-custom-domain-cannot-be-deleted-rejected, acm__apigateway__kms.private-custom-domain-holds-a-decrypt-only-tls-grant-until-deleted. Code: services/service-com-amazonaws-apigateway-backplanecontrolservice/src/state.rs lines 4663-4716 (`service_arn`, `domain_name_arn`), src/ops/create_domain_name.rs line 618.

Cause 2 of 2: creating a REGIONAL custom domain name on an imported certificate creates no grant on the AWS managed aws/acm key, and ACM never lists the domain as a user of the certificate.
AWS: recorded behavior only (the KMS grant is not in any service's Smithy model). When a custom domain name is configured to present an ACM certificate, the TLS connection manager is given a grant on the account's AWS managed `alias/aws/acm` key: grantee principal `tlsconnectionmanager.<region>.amazonaws.com`, `Operations` exactly `["Decrypt"]`, and `Constraints.EncryptionContextEquals` naming the certificate (`aws:acm:arn`) — the recording shows at least `Decrypt` among the operations for the regional case. ACM then reports a user of the certificate in `DescribeCertificate.Certificate.InUseBy`, and `DeleteCertificate` on it is refused 400 `ResourceInUseException` with the message `Certificate <certificateArn> in account <accountId> is in use.` (fixed text `Certificate `, ` in account `, ` is in use.`; the variable parts are the certificate ARN from the request and the account id from state). Deleting the domain name retires the grant and empties `InUseBy`, after which the same DeleteCertificate succeeds.
Emulator: no grant naming the certificate ever appears on the key `alias/aws/acm` resolves to. The check polls ListGrants for one and is killed at the harness budget ("Check timed out after 60.0s") before it can reach the InUseBy and ResourceInUseException assertions, so the whole in-use/retire lifecycle is unobservable.
Why: a client that audits which services hold grants on the ACM managed key sees none, and the guard that protects a certificate in use is absent — a certificate a live domain name is presenting can be deleted, silently breaking the endpoint.
Fix: the CreateDomainName handler's post-store cross-service step, beside the certificate-association record it already writes — it must also create the TLS connection manager grant on the account's aws/acm key, and the DeleteDomainName/UpdateDomainName paths must retire it. The certificate-association directory the handler already updates is what ACM's InUseBy and its ResourceInUseException refusal must be computed from.
Traces: acm__apigateway__kms.regional-domain-holds-aws-acm-key-grant-and-certificate-delete-rejected-while-in-use. Code: services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/create_domain_name.rs lines 711-736.

## Evidence
Cause 1 — expected vs actual:
  expected domainNameArn: arn:aws:apigateway:<region>:<account>:/domainnames/<domainName>+<domainNameId>
  actual   domainNameArn: arn:aws:apigateway:<region>::/domainnames/<domainName>+<domainNameId>  (empty account field)
Failing assertions (both checks, line 171 of each generated check file):
  AssertionError: domainNameArn is not arn:aws:apigateway:<region>:<account>:/domainnames/<name>+<id>
Source of the actual value: services/service-com-amazonaws-apigateway-backplanecontrolservice/src/state.rs:4663
  pub fn service_arn(region: &str, resource_path: &str) -> String { format!("arn:aws:{ARN_SERVICE}:{region}::{resource_path}") }
which state.rs:4709 `domain_name_arn` and ops/create_domain_name.rs:618 store into the record.

Cause 2 — expected vs actual:
  expected, after CreateDomainName(regionalCertificateArn=<imported cert>, endpointConfiguration={types:[REGIONAL]}):
    kms:ListGrants on the key alias/aws/acm resolves to -> >= 1 grant whose Constraints.EncryptionContextEquals["aws:acm:arn"] == <certArn>, Operations containing "Decrypt";
    acm:DescribeCertificate(<certArn>).Certificate.InUseBy -> >= 1 entry;
    acm:DeleteCertificate(<certArn>) -> 400 ResourceInUseException "Certificate <arn> in account <account> is in use.";
    after DeleteDomainName -> 0 such grants, then DeleteCertificate succeeds and DescribeCertificate -> ResourceNotFoundException "Could not find certificate <arn>."
  actual: 0 grants ever appear; the poll (`_poll(..., budget_s=180, what="a grant on aws/acm naming the certificate")`) never satisfies and the check is killed:
    Error: Check timed out after 60.0s
Note the same key reads correctly otherwise: kms:DescribeKey(alias/aws/acm) -> (KeyManager, KeyState, KeyUsage) == ("AWS", "Enabled", "ENCRYPT_DECRYPT") passed, so the key exists and only the grant is missing.

## Steps to Reproduce
Cause 1:
1. acm:ImportCertificate a self-signed leaf+key for <host>.
2. apigateway:CreateDomainName(domainName=<host>, certificateArn=<certArn>, endpointConfiguration={"types":["PRIVATE"]}, securityPolicy="TLS_1_2", policy=<execute-api resource policy>).
3. Read `domainNameArn` from the 201 body (and from GetDomainName(domainName=<host>, domainNameId=<id>)). Observe the account field between the region and `:/domainnames/` is empty; AWS puts the caller's account id there.

Cause 2:
1. acm:ImportCertificate a self-signed leaf+key for <host>.
2. kms:DescribeKey(KeyId="alias/aws/acm") -> note KeyId; kms:ListGrants(KeyId=<that>) -> no grant names <certArn> (correct at this point).
3. apigateway:CreateDomainName(domainName=<host>, regionalCertificateArn=<certArn>, endpointConfiguration={"types":["REGIONAL"]}, securityPolicy="TLS_1_2").
4. Poll kms:ListGrants(KeyId=<aws/acm key id>) for a grant whose Constraints.EncryptionContextEquals["aws:acm:arn"] == <certArn>. None ever appears.
5. acm:DescribeCertificate(<certArn>) -> InUseBy stays empty, and acm:DeleteCertificate(<certArn>) is NOT refused ResourceInUseException.
