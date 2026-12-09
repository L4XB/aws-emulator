Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__kms.private-domain-name-grants-tls-connection-manager-decrypt-on-acm-key apigateway__kms.deleting-private-domain-name-retires-tls-connection-manager-grant apigateway__kms.replacing-private-domain-certificate-moves-tls-connection-manager-grant apigateway__kms.private-domain-name-on-deleted-certificate-rejected
Issue-Key: apigateway__kms.private-domain-name-grants-tls-connection-manager-decrypt-on-acm-key|run#19|AssertionError|assert len(grants) == 1, (
Issue-Key: apigateway__kms.deleting-private-domain-name-retires-tls-connection-manager-grant|run#18|AssertionError|assert len(grants) == 1, f"expected one grant while the domain name exists, found {len(grants)}"
Issue-Key: apigateway__kms.replacing-private-domain-certificate-moves-tls-connection-manager-grant|run#17|AssertionError|assert len(before) == 1, f"the first certificate has {len(before)} grant(s), expected one"
Issue-Key: apigateway__kms.private-domain-name-on-deleted-certificate-rejected|run#13|AssertionError|raise AssertionError("a private domain name on a deleted certificate was created")
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# apigateway__kms: 2 causes — a private custom domain name creates no tlsconnectionmanager Decrypt grant on aws/acm, and CreateDomainName accepts a deleted certificate

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomainName

## Description
Two net-new root causes in CreateDomainName/DeleteDomainName for private custom domain names.

Cause 1 of 3... (see numbering below). Cause 1 of 2: a private custom domain name never gives the TLS connection manager a grant on the AWS managed aws/acm key, so no grant is created, moved on a certificate replacement, or retired on delete.
AWS: recorded behavior only — the grant is not described in any service's Smithy model; the recording and the AWS data-protection documentation for API Gateway establish it. On CreateDomainName for a PRIVATE endpoint naming an ACM `certificateArn`, exactly ONE grant appears on the key `alias/aws/acm` resolves to (the account's AWS managed ACM key, `KeyManager == "AWS"`), with: `GranteePrincipal == "tlsconnectionmanager.<region>.amazonaws.com"` (the variable part is the domain name's Region), `Operations == ["Decrypt"]` and nothing else, `Constraints.EncryptionContextEquals == {"aws:acm:arn": <certificateArn>, "aws:apigateway:arn": <domainNameArn>}` (both values taken from the request and the created record), and `KeyId` ending `:key/<aws/acm key id>`. Replacing the domain name's certificate retires that grant and creates an equivalent one bound to the NEW certificate ARN and the SAME domain name ARN; DeleteDomainName retires it, leaving zero grants naming the certificate.
Emulator: zero grants ever exist. kms:ListGrants on the aws/acm key never returns an entry whose grantee is `tlsconnectionmanager.<region>.amazonaws.com` with `aws:acm:arn == <certArn>` — the three checks below report "expected one TLS connection manager grant for the certificate, found 0: []", "expected one grant while the domain name exists, found 0" and "the first certificate has 0 grant(s), expected one". Nothing in CreateDomainName touches KMS; its post-store cross-service step records only the certificate-association directory entry.
Why: the grant is how a client sees, and audits, that API Gateway may decrypt the certificate it is presenting. With no grant, a key-policy/grant audit of the ACM managed key reports nothing for a live private domain, a certificate-rotation path cannot be verified to move the grant, and a delete cannot be verified to retire it — every grant-based assertion about a custom domain name is unobservable.
Fix: the CreateDomainName handler's post-store cross-service step (beside the certificate-association record it already writes) must create the grant on the account's aws/acm key, UpdateDomainName must retire-and-recreate it when the certificate member changes, and DeleteDomainName must retire it.
Traces: apigateway__kms.private-domain-name-grants-tls-connection-manager-decrypt-on-acm-key, apigateway__kms.deleting-private-domain-name-retires-tls-connection-manager-grant, apigateway__kms.replacing-private-domain-certificate-moves-tls-connection-manager-grant. Code: services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/create_domain_name.rs lines 711-736.

Cause 2 of 2: CreateDomainName accepts a `certificateArn` naming a certificate ACM holds NO record of (one that has been deleted) and stores the domain name.
AWS: Smithy — CreateDomainName declares `BadRequestException` (client error, HTTP 400). A certificate the calling account does not own — including one that no longer exists — is refused with code `BadRequestException` and the message `The certificate provided must be owned by the account creating the domain.` That message is entirely FIXED text: it carries no part of the request (no ARN, no member name), which is what distinguishes it from the not-ISSUED and unreadable-ARN refusals.
Emulator: the create succeeds and a domain name is stored ("a private domain name on a deleted certificate was created"). The gate that resolves the named certificates, `crate::state::acm_certificate_state::resolve_certificates_issued`, asks ACM DescribeCertificate and maps EVERY error answer — including ResourceNotFoundException for a certificate that is not there — to `Answer::Unknown`, which "refuses nothing" (src/state/acm_certificate_state.rs lines 169-181, 224-227). Only a certificate ACM reports in a non-ISSUED modelled status is refused, and then with the different message `Certificate is not in an ISSUED state, and cannot be used`.
Why: a client gets a 201 and a stored `DomainName` for a configuration that can never complete a TLS handshake, instead of the 400 that tells it the certificate is gone. Worse, the record enters state and must then be cleaned up, and the certificate-association directory records a reference to a certificate that does not exist.
Fix: the certificate precondition in the CreateDomainName handler's validation — a certificate ACM answers `ResourceNotFoundException` for (as opposed to a hop that genuinely could not be made) must be read as a certificate this account does not own and refused `BadRequestException` with the ownership message, before anything is minted or stored. The same reading applies to UpdateDomainName, which shares the gate.
Traces: apigateway__kms.private-domain-name-on-deleted-certificate-rejected. Code: services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/create_domain_name.rs lines 528-549; src/state/acm_certificate_state.rs lines 140-230.

Related but NOT the same as any open issue: 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md covers other admitted-request clusters and names neither the certificate-ownership refusal nor the aws/acm grant; 20261209T020246Z-apigateway-custom-domain-and-portal-responses-publish-unroutable.md covers published host names, not grants.

## Evidence
Cause 1 — expected vs actual.
After CreateDomainName(domainName=<host>, certificateArn=<certArn>, endpointConfiguration={"types":["PRIVATE"]}, securityPolicy="TLS_1_2", policy=<execute-api policy>):
  expected: kms:ListGrants(KeyId=<key alias/aws/acm resolves to>) contains exactly ONE grant with
      GranteePrincipal = "tlsconnectionmanager.<region>.amazonaws.com"
      Operations       = ["Decrypt"]
      Constraints.EncryptionContextEquals = {"aws:acm:arn": <certArn>, "aws:apigateway:arn": <domainNameArn>}
      KeyId endswith ":key/<aws-acm-key-id>"
  actual: 0 matching grants, after polling to the check's deadline.
Failing assertions:
  private-domain-name-grants-tls-connection-manager-decrypt-on-acm-key (line 158):
    AssertionError: expected one TLS connection manager grant for the certificate, found 0: []
  deleting-private-domain-name-retires-tls-connection-manager-grant (line 154):
    AssertionError: expected one grant while the domain name exists, found 0
  replacing-private-domain-certificate-moves-tls-connection-manager-grant (line 179):
    AssertionError: the first certificate has 0 grant(s), expected one
The key itself is fine: kms:DescribeKey("alias/aws/acm") -> KeyManager == "AWS" asserted and passed.

Cause 2 — expected vs actual.
Given a certificate that was imported and then deleted (acm:DescribeCertificate(<deadArn>) -> ResourceNotFoundException, asserted and passing):
  expected: apigateway:CreateDomainName(domainName=<host>, certificateArn=<deadArn>, endpointConfiguration={"types":["PRIVATE"]}, ...)
            -> HTTP 400, Error.Code "BadRequestException",
               Error.Message "The certificate provided must be owned by the account creating the domain."
            and no domain name under <host>, and no grant for <deadArn>.
  actual:   HTTP 201 with a created DomainName; the check's else-branch fires:
    AssertionError: a private domain name on a deleted certificate was created  (line 169)
Code path producing the accept — services/service-com-amazonaws-apigateway-backplanecontrolservice/src/state/acm_certificate_state.rs:169-181:
    Err(error) => { warn!(..."the certificate manager did not report the certificate's state"); Answer::Unknown }
and :224-227: `Answer::Unknown | Answer::Issued(true) => {}` — i.e. a not-found certificate refuses nothing.

## Steps to Reproduce
Cause 1:
1. acm:ImportCertificate a self-signed leaf+key for <host>.
2. kms:DescribeKey(KeyId="alias/aws/acm") -> <keyId>.
3. apigateway:CreateDomainName(domainName=<host>, certificateArn=<certArn>, endpointConfiguration={"types":["PRIVATE"]}, securityPolicy="TLS_1_2", policy=<execute-api resource policy>).
4. Poll kms:ListGrants(KeyId=<keyId>) for a grant with GranteePrincipal "tlsconnectionmanager.<region>.amazonaws.com" and EncryptionContextEquals["aws:acm:arn"] == <certArn>. None appears.
5. Import a second certificate for the same host and apigateway:UpdateDomainName to swap `certificateArn`: no grant moves. apigateway:DeleteDomainName: there is nothing to retire.

Cause 2:
1. acm:ImportCertificate a self-signed leaf+key for <host>, then acm:DeleteCertificate on it.
2. Confirm acm:DescribeCertificate(<deadArn>) raises ResourceNotFoundException.
3. apigateway:CreateDomainName(domainName=<host>, certificateArn=<deadArn>, endpointConfiguration={"types":["PRIVATE"]}, securityPolicy="TLS_1_2", policy=<execute-api resource policy>).
4. The call returns 201 and GetDomainNames lists the domain; AWS answers 400 BadRequestException "The certificate provided must be owned by the account creating the domain." and lists nothing.
