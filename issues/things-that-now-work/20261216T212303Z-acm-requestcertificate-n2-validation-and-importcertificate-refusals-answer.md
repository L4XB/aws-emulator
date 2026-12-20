Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.certificate-usage-without-an-n2-root-hierarchy-rejected acm.request-certificate-usage-without-n2-root-rejected acm.request-certificate-usage-without-root-hierarchy-rejected acm.request-certificate-sfg2-client-auth-only-rejected acm.request-client-auth-only-on-sfg2-root-rejected acm.sfg2-root-hierarchy-with-client-auth-only-usage-rejected acm.request-certificate-root-hierarchy-with-private-ca-arn-rejected acm.request-certificate-root-hierarchy-with-private-ca-rejected acm.request-n2-root-with-certificate-authority-arn-rejected acm.request-certificate-non-n2-root-hierarchy-type-rejected acm.import-certificate-ed25519-key-rejected acm.import-certificate-encrypted-private-key-rejected acm.import-passphrase-encrypted-private-key-rejected acm.import-certificate-not-yet-valid-rejected acm.import-not-yet-valid-certificate-rejected acm.reimport-with-tags-rejected
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.certificate-usage-without-an-n2-root-hierarchy-rejected|run#5|AssertionError|assert code == "ValidationException", f"CertificateUsage alone gave {code!r}: {message!r}"
Issue-Key: acm.request-certificate-usage-without-n2-root-rejected|run#4|AssertionError|assert got == ("ValidationException", "Certificate usage CLIENT_AND_SERVER_AUTH requires an N2 root hierarchy type."), (
Issue-Key: acm.request-certificate-usage-without-root-hierarchy-rejected|run#7|AssertionError|assert got == (
Issue-Key: acm.request-certificate-sfg2-client-auth-only-rejected|run#7|AssertionError|assert got == (
Issue-Key: acm.request-client-auth-only-on-sfg2-root-rejected|run#6|AssertionError|assert got == ("ValidationException", "Certificate usage CLIENT_AUTH_ONLY is not supported for root hierarchy type N2_SFG2_AMAZON_MANAGED."), (
Issue-Key: acm.sfg2-root-hierarchy-with-client-auth-only-usage-rejected|run#5|AssertionError|assert code == "ValidationException", f"SFG2 with CLIENT_AUTH_ONLY answered {code!r}: {message!r}"
Issue-Key: acm.request-certificate-root-hierarchy-with-private-ca-arn-rejected|run#8|AssertionError|assert got == (
Issue-Key: acm.request-certificate-root-hierarchy-with-private-ca-rejected|run#6|AssertionError|assert got == (
Issue-Key: acm.request-n2-root-with-certificate-authority-arn-rejected|run#6|AssertionError|assert got == (
Issue-Key: acm.request-certificate-non-n2-root-hierarchy-type-rejected|run#7|AssertionError|assert (code, message) == (
Issue-Key: acm.import-certificate-ed25519-key-rejected|run#14|AssertionError|assert got == ("ValidationException", "Passed PEM was not a private key of a valid type."), (
Issue-Key: acm.import-certificate-encrypted-private-key-rejected|run#10|AssertionError|assert got == ("ValidationException", "Passed PEM was not a private key."), (
Issue-Key: acm.import-passphrase-encrypted-private-key-rejected|run#8|AssertionError|assert got == ("ValidationException", "Passed PEM was not a private key."), f"importing an encrypted key gave {got!r}"
Issue-Key: acm.import-certificate-not-yet-valid-rejected|run#17|AssertionError|assert fresh == expected, f"importing a not-yet-valid certificate answered {fresh!r}"
Issue-Key: acm.import-not-yet-valid-certificate-rejected|run#18|AssertionError|assert got == (
Issue-Key: acm.reimport-with-tags-rejected|run#16|AssertionError|assert refusal == ("ValidationException", "Tagging is not permitted on re-import."), f"a reimport with Tags gave {refusal!r}"
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm: RequestCertificate N2 validation and ImportCertificate refusals answer the wrong error class and message (8 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestCertificate

## Description
Eight independent root causes, all in ACM's request-validation layer: every one of them refuses the request (so the effect is correctly absent) but with an error code and/or message text that is not the one AWS serves. A client that branches on the error code or matches the message never recognises the refusal. All eight must be closed before this issue is submitted.

Cause 1 of 8: RequestCertificate with CertificateUsage and no RootHierarchyType.
AWS: recorded behavior only — the Smithy model declares RequestCertificate's errors as InvalidArnException / InvalidDomainValidationOptionsException / InvalidParameterException / InvalidTagException / LimitExceededException / TagPolicyException / TooManyTagsException and does not model this refusal, and it models CertificateUsage (enum CLIENT_AND_SERVER_AUTH, CLIENT_AUTH_ONLY) and RootHierarchyType (enum N2_AMAZON_MANAGED, N2_SFG2_AMAZON_MANAGED) without stating their interaction. The recordings show HTTP 400 with error code ValidationException and the message "Certificate usage <CertificateUsage> requires an N2 root hierarchy type." — fixed text "Certificate usage " ... " requires an N2 root hierarchy type." with the usage value taken verbatim from the request (CLIENT_AND_SERVER_AUTH and CLIENT_AUTH_ONLY both appear).
Emulator: answers code InvalidParameterException with "You can specify CertificateUsage only when RootHierarchyType is N2_AMAZON_MANAGED or N2_SFG2_AMAZON_MANAGED." — a different error code and emulator-authored wording that names neither the usage the request sent nor AWS's rule sentence.
Why: a client that catches ValidationException (or matches the sentence) sees an InvalidParameterException it does not handle, and retry/branching logic built on the modeled error set diverges.
Fix: the RequestCertificate handler's N2 input validation in the acm crate — the refusal this rule raises must carry the ValidationException class and AWS's message template.
Traces: acm.certificate-usage-without-an-n2-root-hierarchy-rejected, acm.request-certificate-usage-without-n2-root-rejected, acm.request-certificate-usage-without-root-hierarchy-rejected.

Cause 2 of 8: RequestCertificate with RootHierarchyType N2_SFG2_AMAZON_MANAGED and CertificateUsage CLIENT_AUTH_ONLY.
AWS: recorded behavior only (the model states the two enums but not which pairings are legal). The recordings show HTTP 400, code ValidationException, message "Certificate usage <CertificateUsage> is not supported for root hierarchy type <RootHierarchyType>." — fixed text "Certificate usage " ... " is not supported for root hierarchy type " ... ".", both values taken from the request.
Emulator: code InvalidParameterException with "A CertificateUsage of CLIENT_AUTH_ONLY is valid only for a RootHierarchyType of N2_AMAZON_MANAGED." — wrong class, and a message that restates the rule in the emulator's own words and interpolates nothing from the request.
Why: same as cause 1; additionally a caller cannot read back which pairing it sent from the message.
Fix: the RootHierarchyType/CertificateUsage compatibility rule in the RequestCertificate handler's validation.
Traces: acm.request-certificate-sfg2-client-auth-only-rejected, acm.request-client-auth-only-on-sfg2-root-rejected, acm.sfg2-root-hierarchy-with-client-auth-only-usage-rejected.

Cause 3 of 8: RequestCertificate with RootHierarchyType together with CertificateAuthorityArn.
AWS: recorded behavior only. HTTP 400, code ValidationException, message "A root hierarchy type cannot be combined with a certificate authority ARN." — the whole sentence is fixed text, no request values.
Emulator: code InvalidParameterException with "You cannot specify RootHierarchyType together with CertificateAuthorityArn."
Why: as cause 1 — wrong error class and a sentence no AWS client matches.
Fix: the mutual-exclusion check between RootHierarchyType and CertificateAuthorityArn in the RequestCertificate handler's validation.
Traces: acm.request-certificate-root-hierarchy-with-private-ca-arn-rejected, acm.request-certificate-root-hierarchy-with-private-ca-rejected, acm.request-n2-root-with-certificate-authority-arn-rejected.

Cause 4 of 8: RequestCertificate with a RootHierarchyType value outside the issuance set.
AWS: recorded behavior only — the model's RootHierarchyType enum holds only N2_AMAZON_MANAGED and N2_SFG2_AMAZON_MANAGED, yet AWS accepts a wider value on the wire and refuses it semantically: HTTP 400, code ValidationException, message "Root hierarchy type <value> is not supported for certificate issuance." — fixed text "Root hierarchy type " ... " is not supported for certificate issuance." with the rejected value from the request (the recording used TLS_AMAZON_MANAGED_PUBLIC).
Emulator: answers ValidationException (correct class) but with the generic shape-constraint sentence "1 validation error detected: Value of the input at 'rootHierarchyType' failed to satisfy constraint: Member must satisfy enum value set: [N2_AMAZON_MANAGED, N2_SFG2_AMAZON_MANAGED]" — i.e. it refuses at the enum wall instead of stating the issuance rule.
Why: a client reading the message learns the member failed an enum constraint rather than that the named hierarchy is not issuable, which is the distinction AWS draws between an unknown value and a known-but-unissuable one.
Fix: the RootHierarchyType handling in the RequestCertificate handler — accept the value at the shape and raise the issuance-support refusal.
Traces: acm.request-certificate-non-n2-root-hierarchy-type-rejected.

Cause 5 of 8: ImportCertificate with an Ed25519 private key.
AWS: Smithy models ValidationException on ImportCertificate (httpError 400); the recording shows code ValidationException with the message "Passed PEM was not a private key of a valid type." — entirely fixed text.
Emulator: ValidationException with "ACM does not support this key type."
Why: the message is part of the contract for this error class; a caller matching AWS's sentence (or presenting it to a user) sees emulator-authored text.
Fix: the key-type validation in the ImportCertificate handler.
Traces: acm.import-certificate-ed25519-key-rejected.

Cause 6 of 8: ImportCertificate with a passphrase-encrypted private key.
AWS: recorded: code ValidationException, message "Passed PEM was not a private key." — entirely fixed text.
Emulator: ValidationException with "The private key is not PEM-encoded or is not valid."
Why: as cause 5 — AWS does not distinguish an encrypted key from a non-key in its wording, and the emulator's sentence belongs to a different (malformed-PEM) class.
Fix: the PrivateKey parsing/validation branch of the ImportCertificate handler.
Traces: acm.import-certificate-encrypted-private-key-rejected, acm.import-passphrase-encrypted-private-key-rejected.

Cause 7 of 8: ImportCertificate (and reimport onto an existing ARN) of a certificate whose notBefore is in the future.
AWS: recorded: code ValidationException, message "The certificate is valid in the future. You can Import a certificate only during its validity period." — entirely fixed text.
Emulator: ValidationException with "The certificate is not valid yet. You can Import a certificate only during its validity period." — the first sentence is reworded.
Why: the message is a requirement; a client matching the recorded sentence does not recognise the refusal.
Fix: the validity-window check in the ImportCertificate handler (the same check must word the future-dated case as AWS does).
Traces: acm.import-certificate-not-yet-valid-rejected, acm.import-not-yet-valid-certificate-rejected.

Cause 8 of 8: ImportCertificate carrying Tags on a reimport (CertificateArn present).
AWS: recorded: code ValidationException, message "Tagging is not permitted on re-import." — entirely fixed text. The stored certificate and its tags are unchanged, and the same reimport without Tags succeeds.
Emulator: code InvalidParameterException with "tags cannot be applied when reimporting a certificate" — wrong class and lower-cased emulator wording.
Why: as cause 1 — a client branching on ValidationException is handed an unmodeled-for-this-rule class.
Fix: the reimport branch of the ImportCertificate handler's Tags validation.
Traces: acm.reimport-with-tags-rejected.

Related open issues that do NOT cover these: 20261214T080001Z-acm-input-validation-wrong-refusal-class-for-invalid.md (invalid ARNs and a different refused import) and 20261022T143245Z-acm-certificate-representation-dns-validation-and-error-message.md.

## Evidence
Cause 1 — expected ('ValidationException', 'Certificate usage CLIENT_AND_SERVER_AUTH requires an N2 root hierarchy type.'); got ('InvalidParameterException', 'You can specify CertificateUsage only when RootHierarchyType is N2_AMAZON_MANAGED or N2_SFG2_AMAZON_MANAGED.').
Cause 2 — expected ('ValidationException', 'Certificate usage CLIENT_AUTH_ONLY is not supported for root hierarchy type N2_SFG2_AMAZON_MANAGED.'); got ('InvalidParameterException', 'A CertificateUsage of CLIENT_AUTH_ONLY is valid only for a RootHierarchyType of N2_AMAZON_MANAGED.').
Cause 3 — expected ('ValidationException', 'A root hierarchy type cannot be combined with a certificate authority ARN.'); got ('InvalidParameterException', 'You cannot specify RootHierarchyType together with CertificateAuthorityArn.').
Cause 4 — expected ('ValidationException', 'Root hierarchy type TLS_AMAZON_MANAGED_PUBLIC is not supported for certificate issuance.'); got ('ValidationException', "1 validation error detected: Value of the input at 'rootHierarchyType' failed to satisfy constraint: Member must satisfy enum value set: [N2_AMAZON_MANAGED, N2_SFG2_AMAZON_MANAGED]").
Cause 5 — expected ('ValidationException', 'Passed PEM was not a private key of a valid type.'); got ('ValidationException', 'ACM does not support this key type.').
Cause 6 — expected ('ValidationException', 'Passed PEM was not a private key.'); got ('ValidationException', 'The private key is not PEM-encoded or is not valid.').
Cause 7 — expected ('ValidationException', 'The certificate is valid in the future. You can Import a certificate only during its validity period.'); got ('ValidationException', 'The certificate is not valid yet. You can Import a certificate only during its validity period.').
Cause 8 — expected ('ValidationException', 'Tagging is not permitted on re-import.'); got ('InvalidParameterException', 'tags cannot be applied when reimporting a certificate').

## Steps to Reproduce
1. RequestCertificate(DomainName=<host>, ValidationMethod=DNS, KeyAlgorithm=RSA_2048, CertificateUsage=CLIENT_AND_SERVER_AUTH) with no RootHierarchyType -> observe code/message (cause 1).
2. RequestCertificate(..., RootHierarchyType=N2_SFG2_AMAZON_MANAGED, CertificateUsage=CLIENT_AUTH_ONLY) (cause 2).
3. RequestCertificate(..., RootHierarchyType=N2_AMAZON_MANAGED, CertificateAuthorityArn=<pca arn>) (cause 3).
4. RequestCertificate(..., RootHierarchyType=TLS_AMAZON_MANAGED_PUBLIC) with client-side parameter validation disabled (cause 4).
5. ImportCertificate with a self-signed Ed25519 certificate and its key (cause 5).
6. ImportCertificate with a PKCS#8 private key encrypted under a passphrase (cause 6).
7. ImportCertificate with a certificate whose notBefore is in the future, both as a new import and as a reimport onto an existing CertificateArn (cause 7).
8. ImportCertificate(CertificateArn=<existing>, Certificate=<replacement>, PrivateKey=<key>, Tags=[...]) (cause 8).
