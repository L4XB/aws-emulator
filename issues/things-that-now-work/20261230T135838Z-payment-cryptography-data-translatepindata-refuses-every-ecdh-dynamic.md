Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys payment-cryptography.ecdh-party-certificate-from-other-ca-rejected payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected
Issue-Key: payment-cryptography-data|TranslatePinData|NotImplemented
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# payment-cryptography-data: TranslatePinData refuses every ECDH/dynamic-key translation with 501 NotImplemented instead of translating the PIN block

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslatePinData

## Description
Cause 1 of 1: TranslatePinData answers HTTP 501 `NotImplemented` for ANY request that carries `IncomingWrappedKey` or `OutgoingWrappedKey`, so the whole ECDH (and dynamic TR-31 key) PIN-translation flow is unreachable.

AWS: `TranslatePinData` models `IncomingWrappedKey`/`OutgoingWrappedKey` as optional members of target `WrappedKey`, whose required `WrappedKeyMaterial` is a union of `Tr31KeyBlock` and `DiffieHellmanSymmetricKey` (target `EcdhDerivationAttributes`, required members `CertificateAuthorityPublicKeyIdentifier`, `PublicKeyCertificate`, `KeyAlgorithm`, `KeyDerivationFunction`, `KeyDerivationHashAlgorithm`, `SharedInformation`). The operation's own documentation states the supported behaviour outright: "Amazon Web Services Payment Cryptography also supports use of dynamic keys and ECDH (Elliptic Curve Diffie-Hellman) based key exchange for this operation... Using ECDH key exchange, you can receive cardholder selectable PINs into Amazon Web Services Payment Cryptography. The ECDH derived key protects the incoming PIN block, which is translated to a PEK encrypted PIN block for use within the service." The modelled success is HTTP 200 with required `PinBlock`, `KeyArn` and `KeyCheckValue`; the modelled error set is AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400) — `NotImplemented`/501 is not a modelled outcome of this operation at all.

So on real AWS a request naming a `DiffieHellmanSymmetricKey` under an `ASYMMETRIC_KEY_PAIR` / `TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT` key with `DeriveKeyUsage=TR31_P0_PIN_ENCRYPTION_KEY`, a counterparty leaf certificate signed by the imported root named in `CertificateAuthorityPublicKeyIdentifier`, and `KeyDerivationFunction` of `ANSI_X963` or `NIST_SP800` with `KeyDerivationHashAlgorithm=SHA_256`, derives the same shared key the counterparty derives (X9.63 KDF / NIST SP800-56A concatenation KDF over the ECDH shared secret with `SharedInformation` as the shared info), reads the ISO 9564 format 4 PIN block under it, and answers a block the counterparty can open to the same PIN. Two refusals that live behind that same code path are also unobservable today and are part of this cause, as recorded by the checks below:
  * a counterparty `PublicKeyCertificate` that is NOT chained to the imported root named by `CertificateAuthorityPublicKeyIdentifier` (same subject and issuer names, signed by a different CA key) must be refused `ValidationException` (HTTP 400) with the message `Invalid certificate chain provided.` — that text is entirely fixed, it interpolates nothing from the request;
  * a refusal must leave the service able to serve the next, trusted translation — the trusted certificate's translation must still return the same PIN before and after the refusal.

Emulator: every such request is refused before any of that is judged. The replay shows HTTP 501, error code `NotImplemented`, message `operation TranslatePinData with a WrappedKey carrying a dynamic or ECDH established PIN encryption key is scaffolded but not implemented in this emulator`. The refusal is unconditional on the mere PRESENCE of either wrapped-key member, so neither the ECDH derivation, nor the certificate-chain check, nor the format-4 translation is ever exercised.

Why: a client that uses ECDH key exchange to receive cardholder-selectable PINs — the documented reveal-PIN and cardholder-PIN-entry flows — cannot run at all against the emulator. Worse, the failure mode is a status and code the operation does not model: botocore surfaces it as a `ClientError` with code `NotImplemented`, so client code that handles the modelled `ValidationException`/`ResourceNotFoundException` set sees an unknown error, and a client testing that a rogue counterparty certificate is REJECTED gets an error for the wrong reason and cannot tell a trust failure from an unimplemented feature — the security property under test silently reads as "refused" either way.

Fix: the TranslatePinData handler's wrapped-key branch (and the ECDH shared-key derivation and certificate-chain validation the data-plane state would need behind it). The handler currently short-circuits on the presence of `incoming_wrapped_key`/`outgoing_wrapped_key` rather than deriving the key the `DiffieHellmanSymmetricKey` names; the chain check against `CertificateAuthorityPublicKeyIdentifier` and the `Invalid certificate chain provided.` ValidationException belong in that same branch's validation, ahead of the derivation.

Traces: services/service-com-amazonaws-paymentcryptographydata-paymentcryptographydataplane/src/ops/translate_pin_data.rs lines 295-303 (the unconditional 501 on either wrapped-key member); the module doc at lines 28-31 records the same gap. Failing checks: payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys (NIST_SP800 KDF, positive translation), payment-cryptography.ecdh-party-certificate-from-other-ca-rejected (ANSI_X963 KDF, trusted translation then rogue-CA refusal then trusted translation again), payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected (positive ECDH control ahead of an ImportKey DeriveKeyUsage refusal that is never reached).

## Evidence
Expected (AWS): HTTP 200 from TranslatePinData with `PinBlock`, `KeyArn` and `KeyCheckValue`, the returned block opening to the request's PIN under the ECDH-derived AES_128 key (X9.63 or NIST SP800-56A KDF over the ECDH secret with the request's `SharedInformation`); and HTTP 400 `ValidationException` with message `Invalid certificate chain provided.` when the counterparty `PublicKeyCertificate` is not signed by the imported root named in `CertificateAuthorityPublicKeyIdentifier`.

Actual (emulator): HTTP 501, code `NotImplemented`, message `operation TranslatePinData with a WrappedKey carrying a dynamic or ECDH established PIN encryption key is scaffolded but not implemented in this emulator`, raised for any request carrying `IncomingWrappedKey` or `OutgoingWrappedKey`.

Three checks fail identically:
- payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys: `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the TranslatePinData operation: operation TranslatePinData with a WrappedKey carrying a dynamic or ECDH established PIN encryption key is scaffolded but not implemented in this emulator`
- payment-cryptography.ecdh-party-certificate-from-other-ca-rejected: same ClientError, raised on the trusted-certificate positive control before the rogue-CA refusal can be observed.
- payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected: same ClientError on the positive control.

Fixed text vs variable parts of the expected refusal: `Invalid certificate chain provided.` is 100% fixed text — no identifier, ARN, name or value from the request appears in it.

## Steps to Reproduce
1. Control plane: ImportKey with KeyMaterial.RootCertificatePublicKey for a self-signed ECC_NIST_P256 CA certificate (KeyUsage TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE, KeyClass PUBLIC_KEY, KeyModesOfUse {Verify:true}); keep its KeyArn as ROOT.
2. Control plane: CreateKey with KeyAttributes {KeyAlgorithm: ECC_NIST_P256, KeyClass: ASYMMETRIC_KEY_PAIR, KeyUsage: TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT, KeyModesOfUse {DeriveKey:true}}, DeriveKeyUsage TR31_P0_PIN_ENCRYPTION_KEY, Exportable true; keep its KeyArn as K3.
3. GetPublicKeyCertificate(KeyIdentifier=K3) and ECDH-exchange a locally generated P-256 party key against it; derive 16 bytes with X9.63-KDF(SHA-256, sharedinfo=SharedInformation) (or ConcatKDF for NIST_SP800) and build an ISO 9564 format 4 PIN block for a PAN/PIN under it.
4. Data plane: TranslatePinData with IncomingKeyIdentifier=OutgoingKeyIdentifier=K3, Incoming/OutgoingWrappedKey={WrappedKeyMaterial:{DiffieHellmanSymmetricKey:{CertificateAuthorityPublicKeyIdentifier: ROOT, PublicKeyCertificate: base64(PEM of the party leaf signed by the CA), KeyAlgorithm: AES_128, KeyDerivationFunction: ANSI_X963, KeyDerivationHashAlgorithm: SHA_256, SharedInformation: <hex>}}}, Incoming/OutgoingTranslationAttributes={IsoFormat4:{PrimaryAccountNumber: <PAN>}}, EncryptedPinBlock=<block>.
5. Observe HTTP 501 NotImplemented instead of a 200 carrying a PinBlock that opens to the PIN.
6. Repeat step 4 with a leaf carrying the SAME public key and the same subject/issuer names but signed by a DIFFERENT CA key, and observe that the expected HTTP 400 ValidationException `Invalid certificate chain provided.` is likewise replaced by the 501.
