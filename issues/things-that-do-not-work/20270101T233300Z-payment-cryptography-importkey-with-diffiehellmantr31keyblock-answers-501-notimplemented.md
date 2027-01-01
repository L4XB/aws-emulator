Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected
Issue-Key: payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected|run#24|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: 19c028314f8cc1a6c57e5d407b06331d48039680

# payment-cryptography: ImportKey with DiffieHellmanTr31KeyBlock answers 501 NotImplemented instead of validating the private key pair's DeriveKeyUsage

> _Note: this issue was identified against the code base at commit `19c028314f8cc1a6c57e5d407b06331d48039680`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportKey

## Description
Cause 1 of 1: ImportKey's ECDH (DiffieHellmanTr31KeyBlock) key-material variant is not served at all — it answers a 501 NotImplemented scaffold refusal — so the DeriveKeyUsage eligibility rule that AWS applies to the referenced ECC key pair is never evaluated. Failing check id: payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected.

AWS: Smithy model ImportKey accepts KeyMaterial: ImportKeyMaterial, a union whose DiffieHellmanTr31KeyBlock member targets ImportDiffieHellmanTr31KeyBlock (required members PrivateKeyIdentifier, CertificateAuthorityPublicKeyIdentifier, PublicKeyCertificate, DeriveKeyAlgorithm, KeyDerivationFunction, KeyDerivationHashAlgorithm, DerivationData, WrappedKeyBlock). ImportKey models ValidationException (httpError 400) among its errors, and the enum DeriveKeyUsage includes both TR31_P0_PIN_ENCRYPTION_KEY and TR31_K1_KEY_BLOCK_PROTECTION_KEY. Recorded behavior: when the PrivateKeyIdentifier names a TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT pair that was created with DeriveKeyUsage TR31_P0_PIN_ENCRYPTION_KEY, AWS refuses the import with HTTP 400 ValidationException and the message "DeriveKeyUsage for the asymmetric key is not supported for the operation. The allowed DeriveKeyUsage is TR31_K1_KEY_BLOCK_PROTECTION_KEY." In that message the two sentences are fixed text; the only variable part is the allowed usage token, which is the DeriveKeyUsage value this operation permits for an ECDH-derived TR-31 key-block import (TR31_K1_KEY_BLOCK_PROTECTION_KEY). No key is created by the refused call, so no key carrying the wrapped working key's KCV exists afterwards. The same P0 pair, CA certificate and NIST_SP800/SHA_256 derivation are accepted on the data plane for PIN translation — the emulator already serves that positive control successfully — so the eligibility rule is specific to ImportKey, not to the key pair.

Emulator: the call is refused with error code "NotImplemented" and message "operation ImportKey for an ECDH derived TR-31 key block is scaffolded but not implemented in this emulator" (a non-modeled code; ImportKey declares no NotImplemented error). Because the handler returns before any validation, the DeriveKeyUsage check is absent entirely: a K1 pair would presumably be refused the same way, and no ECDH import can ever succeed.

Why: a client that imports working keys over ECDH (the documented keys-import flow) cannot import at all, and a client that tests the negative path receives an unmodeled error code its SDK cannot classify — botocore surfaces "NotImplemented" rather than ValidationException, so retry/branching on ValidationException never fires and the guard that the wrong DeriveKeyUsage is rejected is silently untested.

Fix: the ImportKey handler's KeyMaterial union dispatch for the DiffieHellmanTr31KeyBlock variant, plus its validation layer — resolve PrivateKeyIdentifier, compare the referenced pair's DeriveKeyUsage against the usage allowed for ECDH key-block import, and emit ValidationException with the message above; then unwrap the TR-31 block under the ECDH-derived KBPK and create the imported key. Do not create any key on the refusal path. This is distinct from the already-open issue 20261230T135838Z-payment-cryptography-exportkey-with-keycryptogram-returns-501-notimplemented.md (ExportKey/KeyCryptogram) and from 20261230T135813Z-payment-cryptography-data-decryptdata-with-an-ecdh-wrapped-key-answers-notimplemented.md (DecryptData data plane); neither covers ImportKey.

Traces: payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected (assertion at check line 222).

## Evidence
Expected (AWS): HTTP 400, Error.Code "ValidationException", Error.Message "DeriveKeyUsage for the asymmetric key is not supported for the operation. The allowed DeriveKeyUsage is TR31_K1_KEY_BLOCK_PROTECTION_KEY."; no key created, so ListKeys(KeyState=CREATE_COMPLETE) shows no key with the refused working key's KeyCheckValue.

Actual (emulator): Error.Code "NotImplemented", Error.Message "operation ImportKey for an ECDH derived TR-31 key block is scaffolded but not implemented in this emulator".

Assertion from the suite:
  AssertionError: importing through the P0 pair was refused with 'NotImplemented': 'operation ImportKey for an ECDH derived TR-31 key block is scaffolded but not implemented in this emulator'

Positive control in the same check PASSED against the emulator: TranslatePinData with IncomingWrappedKey/OutgoingWrappedKey = DiffieHellmanSymmetricKey over the same K3/P0 pair returned a format-4 PIN block decoding to the original PIN, so the key pair, CA import and derivation parameters are all accepted elsewhere.

## Steps to Reproduce
1. pc = client("payment-cryptography").
2. Generate a self-signed P-256 CA and a leaf certificate for a party key under it; ImportKey(KeyMaterial={RootCertificatePublicKey:{KeyAttributes:{KeyAlgorithm:ECC_NIST_P256, KeyClass:PUBLIC_KEY, KeyUsage:TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE, KeyModesOfUse:{Verify:true}}, PublicKeyCertificate:<b64 PEM of CA>}}) -> note its KeyArn as the CA identifier.
3. CreateKey(KeyAttributes={KeyAlgorithm:ECC_NIST_P256, KeyClass:ASYMMETRIC_KEY_PAIR, KeyUsage:TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT, KeyModesOfUse:{DeriveKey:true}}, DeriveKeyUsage="TR31_P0_PIN_ENCRYPTION_KEY", Exportable=true) -> k3_arn.
4. GetPublicKeyCertificate(KeyIdentifier=k3_arn); derive the shared AES-128 key with ECDH + NIST SP800-56 ConcatKDF/SHA-256 over SharedInformation "5E6F7A8B"; build a TR-31 version D block carrying an AES-128 working key under that derived key.
5. ImportKey(KeyMaterial={DiffieHellmanTr31KeyBlock:{PrivateKeyIdentifier:k3_arn, CertificateAuthorityPublicKeyIdentifier:<CA KeyArn>, PublicKeyCertificate:<b64 PEM of party cert>, DeriveKeyAlgorithm:"AES_128", KeyDerivationFunction:"NIST_SP800", KeyDerivationHashAlgorithm:"SHA_256", DerivationData:{SharedInformation:"5E6F7A8B"}, WrappedKeyBlock:<TR-31 D block>}}).
6. Observe: the emulator answers NotImplemented; AWS answers 400 ValidationException "DeriveKeyUsage for the asymmetric key is not supported for the operation. The allowed DeriveKeyUsage is TR31_K1_KEY_BLOCK_PROTECTION_KEY."
7. Confirm no key was created: ListKeys(KeyState="CREATE_COMPLETE") must contain no key whose KeyCheckValue equals the CMAC-based KCV of the working key.
