Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.ecdh-party-certificate-from-other-ca-rejected payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys
Issue-Key: payment-cryptography-data|TranslatePinData|NotImplemented
Issue-Finder-Service: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# TranslatePinData refuses every ECDH (DiffieHellmanSymmetricKey) wrapped key with an unmodeled NotImplemented error

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslatePinData

## Description
Cause 1 of 1: TranslatePinData answers NotImplemented whenever IncomingWrappedKey/OutgoingWrappedKey carries a dynamically established (ECDH) PIN encryption key, so no ECDH PIN translation can be exercised at all. Failing check ids: payment-cryptography.ecdh-party-certificate-from-other-ca-rejected, payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected, payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys.

AWS: Smithy (com-amazonaws-paymentcryptographydata-paymentcryptographydataplane) models TranslatePinData with optional members IncomingWrappedKey and OutgoingWrappedKey of shape WrappedKey, whose WrappedKeyMaterial union includes DiffieHellmanSymmetricKey (CertificateAuthorityPublicKeyIdentifier, PublicKeyCertificate, KeyAlgorithm, KeyDerivationFunction, KeyDerivationHashAlgorithm, SharedInformation). Its modeled errors are exactly AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429) and ValidationException(400) — there is no NotImplemented error in the model or in the service's common errors. On real AWS the operation derives the AES key through ECDH from the named K3 key pair and the counterparty's certificate, translates the ISO-9564 format-4 PIN block to the outgoing derived key, and returns PinBlock, KeyArn and KeyCheckValue (the outgoing derived key's KCV under the requested KeyCheckValueAlgorithm). Changing SharedInformation or KeyDerivationFunction between incoming and outgoing must produce different derived keys, so the outgoing block opens only under the outgoing key. When the supplied PublicKeyCertificate is not signed by the key named in CertificateAuthorityPublicKeyIdentifier, AWS refuses with ValidationException (HTTP 400) and the message "Invalid certificate chain provided." — that message is entirely fixed text, with no values taken from the request.

Emulator: every such call is refused with error code NotImplemented and the message "operation TranslatePinData with a WrappedKey carrying a dynamic or ECDH established PIN encryption key is scaffolded but not implemented in this emulator". The refusal is unconditional: the trusted-certificate positive control, the rogue-CA negative control, and the plain ECDH round trip all hit it, and the three checks above abort there before reaching their assertions (one of them also never reaches the subsequent ImportKey DiffieHellmanTr31KeyBlock refusal it means to assert).

Why: a client doing PIN translation under an ECDH-established PEK gets an error code that is not in the service model, so SDK/botocore error handling that branches on the modeled errors cannot classify it, retry logic sees an unknown code, and the entire ECDH key-agreement PIN path (the documented way to translate PIN blocks with a counterparty-derived key) is unusable. Certificate-chain validation is likewise unobservable, so a client cannot distinguish a trusted from an untrusted counterparty certificate.

Fix: the TranslatePinData handler in the payment-cryptography-data service crate — the scaffold branch that raises NotImplemented for WrappedKeyMaterial/DiffieHellmanSymmetricKey must be replaced with real ECDH derivation (X9.63 and NIST SP800-56A ConcatKDF, SHA_256, AES_128) plus the certificate-chain check that answers ValidationException 400 "Invalid certificate chain provided." when the leaf is not signed by the imported root named in CertificateAuthorityPublicKeyIdentifier, and the output serializer must report the outgoing derived key's KeyCheckValue.

Traces: payment-cryptography.ecdh-party-certificate-from-other-ca-rejected (expects the good leaf to translate and the rogue leaf to be refused ValidationException "Invalid certificate chain provided."); payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected (positive control translation under a DeriveKeyUsage=TR31_P0_PIN_ENCRYPTION_KEY K3 pair); payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys (incoming NIST_SP800 key vs outgoing ANSI_X963 key, PinBlock and CMAC KeyCheckValue).

## Evidence
Expected (AWS): TranslatePinData with IncomingWrappedKey/OutgoingWrappedKey = {WrappedKeyMaterial:{DiffieHellmanSymmetricKey:{...}}} returns HTTP 200 with PinBlock/KeyArn/KeyCheckValue; an untrusted leaf certificate returns HTTP 400 ValidationException with Message "Invalid certificate chain provided."

Actual (emulator): botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the TranslatePinData operation: operation TranslatePinData with a WrappedKey carrying a dynamic or ECDH established PIN encryption key is scaffolded but not implemented in this emulator — for every ECDH wrapped key, including the positive controls. NotImplemented is not among the operation's modeled errors (AccessDeniedException, InternalServerException, ResourceNotFoundException, ThrottlingException, ValidationException).

## Steps to Reproduce
1. payment-cryptography: ImportKey a RootCertificatePublicKey (ECC_NIST_P256, PUBLIC_KEY, TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE, Verify) holding a self-signed CA certificate.
2. payment-cryptography: CreateKey with KeyAttributes {ECC_NIST_P256, ASYMMETRIC_KEY_PAIR, TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT, KeyModesOfUse {DeriveKey:true}} and DeriveKeyUsage=TR31_P0_PIN_ENCRYPTION_KEY; GetPublicKeyCertificate for its leaf.
3. Off-box, ECDH-agree with that leaf using a counterparty EC key certified by the CA from step 1, derive an AES-128 key (ANSI_X963 or NIST_SP800, SHA_256, SharedInformation hex), and build an ISO format-4 PIN block.
4. payment-cryptography-data: TranslatePinData with IncomingKeyIdentifier/OutgoingKeyIdentifier = the K3 ARN, IncomingWrappedKey/OutgoingWrappedKey = {WrappedKeyMaterial:{DiffieHellmanSymmetricKey:{CertificateAuthorityPublicKeyIdentifier: root ARN, PublicKeyCertificate: counterparty leaf, KeyAlgorithm: AES_128, KeyDerivationFunction: ANSI_X963, KeyDerivationHashAlgorithm: SHA_256, SharedInformation: <hex>}}}, ISO format-4 translation attributes and the enciphered block.
5. Observe NotImplemented instead of a 200 with PinBlock/KeyArn/KeyCheckValue.
6. Repeat with a leaf signed by a different CA and observe it is not refused with ValidationException "Invalid certificate chain provided." either.
