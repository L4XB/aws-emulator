Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 09b1e69b1c68029f8bee911b59f8589ae74ce0e4

# SCEP plane advertises only the AES capability (AES128-CBC) but seals its CertRep under aes256-CBC, breaking its own "a capability states the algorithm the CA uses" rule

_Filed: 2026-12-08T11:10:20Z_
_Operation: CreateChallenge | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `09b1e69b1c68029f8bee911b59f8589ae74ce0e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The challenge password `CreateChallenge` mints is consumed by the connector's SCEP data plane (`PKIOperation`), and that plane tells a device what it can do through `GetCACaps`. It advertises exactly three capabilities — `AES`, `POSTPKIOperation`, `SHA-256` — and `capabilities.rs` quotes RFC 8894's own definition of the first: "CA supports the AES128-CBC encryption algorithm". The same module states the rule it applies when deciding what to advertise: a capability names "the algorithm the CA uses", which is why `SHA-512` is deliberately NOT advertised even though a device's signature is READ under SHA-512 — because the CA itself signs under SHA-256.

The content-encryption side breaks that very rule in the symmetric case. The plane READS a request's `pkcsPKIEnvelope` under either aes128-CBC or aes256-CBC, but the `pkcsPKIEnvelope` it SEALS in the `CertRep` is always aes256-CBC (`ID_AES_256_CBC` / `AES_256`). So the one content-encryption algorithm "the CA uses" for its own answer is AES-256-CBC, while the only capability advertised for content encryption names AES128-CBC. A device that implements exactly what the capability list promises (AES128-CBC) sends an enrolment the plane accepts and then receives a reply it cannot decrypt — the enrolment outcome and the issued certificate are unreadable to it. By the module's own SHA-512 reasoning, this is the mismatch the module refuses to make for digests.

The plane already holds the AES-128-CBC primitive it would need for the answer (`content_encryption_algorithm` maps `ID_AES_128_CBC` to `AES_128`), so this is not a feature the crate never attempts: it is one half of an implemented pair contradicting the rule the other half is written to.

## Evidence

The advertised list and the rule for advertising, `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/capabilities.rs:7-9`:
```
//! separated by `<LF>` characters" (RFC 8894 section 3.5.2). A capability is advertised here
//! only where this plane really implements it, because a client reads the list to decide how
//! to send its next message: advertising one that is not served would make the client send a
//! message that is then refused.
```
What `AES` is quoted to mean, and what the module claims the answer is encrypted under — `capabilities.rs:14-15`:
```
//! * `AES` — "CA supports the AES128-CBC encryption algorithm": an enrolment's
//!   `pkcsPKIEnvelope` is read under AES-CBC, and the answer's is encrypted under it;
```
The rule the module applies to decide what a capability states — `capabilities.rs:25-27`:
```
//! reason even though a device's own signature is READ under it ([`super::pki_message`]): what
//! a capability states is the algorithm the CA uses, and the CA signs under SHA-256.
```
and the list itself, `capabilities.rs:35`:
```
const CAPABILITIES: &[&str] = &["AES", "POSTPKIOperation", "SHA-256"];
```

The other side — `src/service/scep/pki_message.rs:94-99`:
```
/// `aes128-CBC` (RFC 3565 section 2.2), one of the two content-encryption algorithms this
/// plane reads a request under.
const ID_AES_128_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.2");

/// `aes256-CBC`, the other — and the one it encrypts an answer under.
const ID_AES_256_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.42");
```
`src/service/scep/pki_message.rs:504-505` (doc of `sealed_envelope`): "The content is encrypted under AES-256-CBC with a key and an initialisation vector drawn from the system's randomness for this one answer", and the code that does it, `pki_message.rs:531` inside `sealed_envelope`:
```
                oid: ID_AES_256_CBC,
```
with `pki_message.rs:618`:
```
        PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, key).ok()?).ok()?;
```
The AES-128 primitive the answer could use is already wired, `pki_message.rs:589-592`:
```
    match *oid {
        ID_AES_128_CBC => Some(&AES_128),
        ID_AES_256_CBC => Some(&AES_256),
```

Test coverage: `tests/all/connector_scep_enrolment.rs:1545` pins the advertised list (`vec!["AES", "POSTPKIOperation", "SHA-256"]`), and the enrolment suite deliberately accepts EITHER algorithm on the answer, `tests/all/connector_scep_enrolment.rs:725-732`:
```
    let (cipher, _length) = if content.content_enc_alg.oid == ID_AES_128_CBC {
        ContentEncryption::Aes128Cbc.cipher()
    } else {
        assert_eq!(
            content.content_enc_alg.oid, ID_AES_256_CBC,
            "case {case:?}: the answer is encrypted under an AES-CBC algorithm"
        );
```
so nothing pins the AES-256 choice: the suite passes either way.

## Steps to Reproduce

1. Create a private CA through Private CA's own front door and drive it to ACTIVE (tests/all/harness.rs::active_private_ca).
2. POST /connectors with that CertificateAuthorityArn, let the clock settle the connector to ACTIVE, and read Connector.Endpoint through GET /connectors/{ConnectorArn}.
3. POST /challenges with that ConnectorArn and note Challenge.Password.
4. GET <Endpoint>?operation=GetCACaps — observe the body `AES\nPOSTPKIOperation\nSHA-256\n`, whose first line capabilities.rs:14 quotes as "CA supports the AES128-CBC encryption algorithm".
5. POST a PKCSReq pkiMessage carrying that challenge password to <Endpoint>?operation=PKIOperation, with its pkcsPKIEnvelope encrypted under aes128-CBC (the algorithm the capability list promises) — observe the enrolment succeeds.
6. Decode the returned CertRep's enclosed EnvelopedData and read encryptedContentInfo.contentEncryptionAlgorithm — observed OID 2.16.840.1.101.3.4.1.42 (aes256-CBC), an algorithm GetCACaps advertises no capability for, so a device limited to the advertised AES128-CBC cannot decrypt the certificates it just enrolled for.
