Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.reimport-dropping-key-encipherment-rejected-for-rsa-not-ecdsa acm.reimport-dropping-server-auth-eku-rejected acm.reimport-removing-an-extended-key-usage-rejected-while-removing-client-auth-is-allowed acm.n2-certificate-defaults-to-exportable-client-and-server-auth acm.n2-certificate-describes-hierarchy-default-usage-and-export acm.n2-certificate-is-export-enabled-by-default acm.n2-certificate-with-export-disabled-refuses-export-rejected acm.dns-validation-record-is-shared-by-certificates-for-one-name acm.deleted-twin-certificate-rejected-while-the-survivor-keeps-the-shared-record acm.inventory-related-resources-identifier-and-page-size-bounds-rejected acm.inventory-usages-of-imported-certificate-rejected-outside-management acm.search-certificates-and-list-past-fifteen-statements-rejected acm.private-certificate-extensions-chain-to-issuing-ca-key acm.acme-new-account-with-a-revoked-external-account-binding-rejected acm.acme-new-account-with-an-expired-eab-rejected
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.reimport-dropping-key-encipherment-rejected-for-rsa-not-ecdsa|_refused#18|AssertionError|raise AssertionError(f"the reimport was accepted: {out!r}")
Issue-Key: acm.reimport-dropping-server-auth-eku-rejected|_refusal#14|AssertionError|raise AssertionError(f"the reimport was expected to be refused but returned {result!r}")
Issue-Key: acm.reimport-removing-an-extended-key-usage-rejected-while-removing-client-auth-is-allowed|_error#16|AssertionError|raise AssertionError(f"expected the reimport to be refused, but it succeeded: {result!r}")
Issue-Key: acm.n2-certificate-defaults-to-exportable-client-and-server-auth|run#10|AssertionError|assert got["Options"]["Export"] == "ENABLED", (
Issue-Key: acm.n2-certificate-describes-hierarchy-default-usage-and-export|run#12|AssertionError|assert n2_export == "ENABLED", (
Issue-Key: acm.n2-certificate-is-export-enabled-by-default|run#8|AssertionError|assert n2["Options"].get("Export") == "ENABLED", (
Issue-Key: acm.n2-certificate-with-export-disabled-refuses-export-rejected|run#7|AssertionError|assert twin_options.get("Export") == "ENABLED", f"the default N2 twin read back {twin_options!r}"
Issue-Key: acm.dns-validation-record-is-shared-by-certificates-for-one-name|run#14|AssertionError|assert one["Name"] == two["Name"], (
Issue-Key: acm.deleted-twin-certificate-rejected-while-the-survivor-keeps-the-shared-record|run#7|AssertionError|assert _record(ctx, acm, dropped) == before, "same-name certificates got different records"
Issue-Key: acm.inventory-related-resources-identifier-and-page-size-bounds-rejected|run#6|AssertionError|assert got == ("ValidationException", f"1 validation error detected: {_PATTERN}"), (
Issue-Key: acm.inventory-usages-of-imported-certificate-rejected-outside-management|run#14|AssertionError|assert msg == (
Issue-Key: acm.search-certificates-and-list-past-fifteen-statements-rejected|_refused#16|AssertionError|raise AssertionError(f"the search was expected to be refused but answered {answer!r}")
Issue-Key: acm.private-certificate-extensions-chain-to-issuing-ca-key|run#25|AssertionError|assert basic.critical is False, f"leaf BasicConstraints critical={basic.critical!r}"
Issue-Key: acm.acme-new-account-with-a-revoked-external-account-binding-rejected|run#30|AssertionError|assert got == want, f"the refusal carried (type, detail) {got!r}, expected {want!r}"
Issue-Key: acm.acme-new-account-with-an-expired-eab-rejected|run#36|AssertionError|assert (problem.get("type"), problem.get("detail")) == (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm: N2 export default, reimport key-usage narrowing, shared DNS validation records, SearchCertificates limits, leaf extensions and ACME EAB refusals diverge (7 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestCertificate

## Description
Seven independent root causes in ACM state and representation. All seven must be closed before this issue is submitted.

Cause 1 of 7: a reimport that drops a Key Usage or an Extended Key Usage the stored certificate has is accepted.
AWS: recorded behavior only (Smithy models ValidationException on ImportCertificate but not this rule; AWS documents it at import-reimport). A reimport onto an existing CertificateArn whose certificate no longer carries a Key Usage the stored one has is refused HTTP 400 ValidationException "New certificate is missing one or more Key Usages supported by the currently imported certificate"; dropping an Extended Key Usage is refused ValidationException "New certificate is missing one or more Extended Key Usages supported by the currently imported certificate" (both sentences are entirely fixed text). Dropping only Client Authentication is the documented exception and is accepted. The refused reimport leaves the stored serial and usages untouched.
Emulator: the reimport returns HTTP 200 with the CertificateArn and replaces the stored certificate — neither the Key Usage nor the Extended Key Usage retention rule is evaluated.
Why: a client can silently narrow a live certificate's usages, breaking the consumers (listeners, SES, mTLS truststores) that depend on them; the guard AWS provides is absent.
Fix: the reimport branch of the ImportCertificate handler — compare the incoming leaf's KeyUsage/ExtendedKeyUsage set against the stored certificate's before writing state.
Traces: acm.reimport-dropping-key-encipherment-rejected-for-rsa-not-ecdsa, acm.reimport-dropping-server-auth-eku-rejected, acm.reimport-removing-an-extended-key-usage-rejected-while-removing-client-auth-is-allowed.

Cause 2 of 7: an Amazon N2 certificate requested without Options is stored with Export DISABLED.
AWS: Smithy CertificateOptions.Export documents the opt-in and that it cannot be updated after creation; the recordings show that a RequestCertificate naming RootHierarchyType=N2_AMAZON_MANAGED and omitting Options stores and describes Options.Export = ENABLED (and CertificateUsage = CLIENT_AND_SERVER_AUTH), while a standard public request without Options stays DISABLED and an explicit N2 Options={Export: DISABLED} is kept.
Emulator: the N2 certificate reads back Options {'CertificateTransparencyLoggingPreference': 'DISABLED', 'Export': 'DISABLED'} — the N2 default is not applied; only the public default is.
Why: Export cannot be changed after creation, so every N2 certificate the emulator mints is permanently un-exportable and ExportCertificate refuses it; a client following the N2 flow can never obtain its private key.
Fix: the Options defaulting in the RequestCertificate handler/state for RootHierarchyType-bearing requests.
Traces: acm.n2-certificate-defaults-to-exportable-client-and-server-auth, acm.n2-certificate-describes-hierarchy-default-usage-and-export, acm.n2-certificate-is-export-enabled-by-default, acm.n2-certificate-with-export-disabled-refuses-export-rejected.

Cause 3 of 7: two certificates requested for the same domain name get different DNS validation records.
AWS: recorded behavior only. The DomainValidationOptions[].ResourceRecord of a DNS-validated certificate is derived from the domain name, not from the certificate: two certificates requested for one name publish the identical CNAME Name (_<32 hex>.<name>.) and Value, a certificate for a different name gets a different pair, and deleting one of the twins leaves the survivor's record unchanged.
Emulator: the two same-name certificates publish different record names (e.g. '_c9817aed09dfc966ebb7e99b4b1dab9e.app.<domain>.' vs '_87661b74393a6e8e6350703aa3c0d334.app.<domain>.') — the label is minted per certificate.
Why: a client that validated one certificate by publishing the CNAME expects every later certificate for the same name to validate off that same record; per-certificate labels force a new DNS write per certificate and make the recorded validation flow unreproducible.
Fix: the validation-record derivation in ACM state — key the CNAME label on the validated domain name, not the certificate id.
Traces: acm.dns-validation-record-is-shared-by-certificates-for-one-name, acm.deleted-twin-certificate-rejected-while-the-survivor-keeps-the-shared-record.

Cause 4 of 7: the inventory identifier pattern refusal is worded "Value of the input at" where AWS words it "Value at".
AWS: Smithy ListInventoryUsages/ListInventoryRelatedResources CertificateIdentifier is required with length 1..64 and pattern ^[a-z0-9]{1,64}$ and the operations declare ValidationException (400). Recorded message: "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}" — fixed text with the member name and the pattern from the model; multiple broken members are joined as "N validation errors detected: <clause>; <clause>".
Emulator: answers ValidationException 400 but with "1 validation error detected: Value of the input at 'certificateIdentifier' failed to satisfy constraint: ..." — the clause prefix reads "Value of the input at" instead of "Value at".
Why: the message is a requirement; a client or test matching AWS's clause text does not recognise it. (Note the SearchCertificates clause AWS words as "Value of the input at 'filterStatement.and'", so the two prefixes are not interchangeable — this is per-operation.)
Fix: the constraint-violation message rendering used by the ACM inventory operations' validation.
Traces: acm.inventory-related-resources-identifier-and-page-size-bounds-rejected, acm.inventory-usages-of-imported-certificate-rejected-outside-management.

Cause 5 of 7: SearchCertificates does not enforce the 15-member limit on an And filter statement.
AWS: recorded behavior only. FilterStatement {"And": [...]} takes at most 15 member statements; a 16th is refused HTTP 400 ValidationException "1 validation error detected: Value of the input at 'filterStatement.and' failed to satisfy constraint: Member must have length less than or equal to 15" — fixed text with the member path and the bound. The bound is on each list's length, so nesting the extra statement one level down is served.
Emulator: the 16-member And is answered HTTP 200 with Results.
Why: a request AWS refuses is served, so a client never learns the statement is over the documented bound and gets results from a filter AWS would not evaluate.
Fix: the FilterStatement validation in the SearchCertificates handler.
Traces: acm.search-certificates-and-list-past-fifteen-statements-rejected.

Cause 6 of 7: a private certificate's leaf BasicConstraints extension is marked critical.
AWS: recorded behavior only. The leaf ACM issues from a private CA carries BasicConstraints with CA=false and critical=false, while KeyUsage is critical=true and the issuing CA's own BasicConstraints has CA=true.
Emulator: the leaf's BasicConstraints is critical=true.
Why: a relying party that inspects or pins the issued chain sees a certificate profile ACM does not produce; criticality changes how strict validators treat the extension.
Fix: the leaf certificate builder used when issuing private certificates in the acm crate.
Traces: acm.private-certificate-extensions-chain-to-issuing-ca-key.

Cause 7 of 7: the ACME newAccount refusal for a revoked or expired external account binding carries the wrong problem detail.
AWS: recorded behavior only (RFC 8555 problem document). A newAccount whose external account binding is revoked or past its ExpiresAt is answered HTTP 403, content-type application/problem+json, with no Location header, and the document reads type "urn:ietf:params:acme:error:unauthorized" and detail "The client lacks sufficient authorization" — the detail is fixed text and does not name the binding's state.
Emulator: answers the correct 403 and type but detail "The external account binding these credentials belong to is no longer in force".
Why: an ACME client surfaces the detail verbatim and a conformance test matches it; the emulator's sentence also leaks which of the two states caused the refusal, a distinction AWS does not make.
Fix: the ACME newAccount handler's external-account-binding refusal in the acm crate.
Traces: acm.acme-new-account-with-a-revoked-external-account-binding-rejected, acm.acme-new-account-with-an-expired-eab-rejected.

## Evidence
Cause 1 — 'the reimport was accepted: {CertificateArn: ..., HTTPStatusCode: 200}' where ValidationException 'New certificate is missing one or more Key Usages supported by the currently imported certificate' / '... Extended Key Usages ...' was expected.
Cause 2 — 'an N2 request without Export stored Export \'DISABLED\''; DescribeCertificate Options {'CertificateTransparencyLoggingPreference': 'DISABLED', 'Export': 'DISABLED'}, expected Export ENABLED.
Cause 3 — "same-name certificates got different record names: '_c9817aed09dfc966ebb7e99b4b1dab9e.app.<domain>.' vs '_87661b74393a6e8e6350703aa3c0d334.app.<domain>.'"; and 'same-name certificates got different records'.
Cause 4 — got "1 validation error detected: Value of the input at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}", expected "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}".
Cause 5 — 'the search was expected to be refused but answered {Results: [...], HTTPStatusCode: 200}'.
Cause 6 — 'leaf BasicConstraints critical=True', expected False.
Cause 7 — refusal document {'type': 'urn:ietf:params:acme:error:unauthorized', 'detail': 'The external account binding these credentials belong to is no longer in force', 'status': 403}, expected detail 'The client lacks sufficient authorization'.

## Steps to Reproduce
1. ImportCertificate a leaf, then reimport onto the same CertificateArn a leaf that drops keyEncipherment (RSA) or serverAuth / emailProtection from the EKU set; observe HTTP 200 instead of ValidationException (cause 1).
2. RequestCertificate(DomainName=<host>, RootHierarchyType=N2_AMAZON_MANAGED) with no Options, then DescribeCertificate and read Options.Export (cause 2).
3. RequestCertificate twice for one DNS-validated domain name and compare DomainValidationOptions[0].ResourceRecord of both (cause 3).
4. ListInventoryUsages / ListInventoryRelatedResources with an uppercase 64-hex CertificateIdentifier and read the message (cause 4).
5. SearchCertificates with FilterStatement {"And": [...16 statements...]} and client-side validation disabled (cause 5).
6. RequestCertificate against a private CA, wait for ISSUED, GetCertificate and inspect the leaf's BasicConstraints criticality (cause 6).
7. Create an ACME endpoint plus an external account binding, revoke it (or let a one-minute binding expire), then POST newAccount with its KeyId/MacKey and read the problem document (cause 7).
