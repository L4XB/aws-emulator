// SPDX-License-Identifier: CC0-1.0

//! The key derivation an ECDH key agreement ends in: the symmetric key two parties
//! compute from the secret they agreed.
//!
//! The agreement itself happens in the key's own store
//! ([`key_store::StoredKey::ecdh_shared_secret`], because the private half never leaves
//! it); what this module owns is the step after it, which is the one both parties have to
//! perform identically for the key to be shared at all: a single-step key derivation
//! function over the agreed secret and the shared information, truncated to the length the
//! derived key's algorithm calls for.
//!
//! Both functions the modelled `KeyDerivationFunction` names are the same concatenation of
//! one hash, differing only in where the block counter sits:
//!
//! * `ANSI_X963` — ANS X9.63 section 5.6.3: `H(Z ‖ counter ‖ SharedInfo)`, the counter a
//!   four-byte big-endian block index starting at 1;
//! * `NIST_SP800` — the single-step KDF of NIST SP 800-56A section 5.8.1:
//!   `H(counter ‖ Z ‖ FixedInfo)`, the same counter ahead of the secret.
//!
//! So two requests that differ only in their `SharedInformation`, their
//! `KeyDerivationFunction` or their `KeyDerivationHashAlgorithm` derive different keys
//! from one agreed secret, which is what binds a derived key to the context the two
//! parties named for it.
//!
//! The hash is `sha2`'s, as everywhere else in this service; the only thing written out is
//! the concatenation each standard defines.

use sha2::{Digest, Sha256, Sha384, Sha512};

/// The modelled `KeyDerivationFunction` value naming the ANS X9.63 derivation
/// (`smithy_query(query="shape",shape="KeyDerivationFunction")`).
const KDF_ANSI_X963: &str = "ANSI_X963";

/// The modelled `KeyDerivationFunction` value naming the NIST SP 800-56A single-step
/// derivation, from the same shape.
const KDF_NIST_SP800: &str = "NIST_SP800";

/// The key `shared_secret` derives under the parameters one `EcdhDerivationAttributes`
/// carries, or the reason those parameters name no derivation this service performs.
///
/// `shared_information` is the member's own hexadecimal value, decoded here: it is the
/// `SharedInfo` of X9.63 and the `FixedInfo` of SP 800-56A, the byte string that "binds
/// the ECDH derived key to the two parties involved or to the context of the key"
/// (`EcdhDerivationAttributes$SharedInformation`).
pub fn derived_key(
    shared_secret: &[u8],
    key_derivation_function: &str,
    key_derivation_hash_algorithm: &str,
    key_algorithm: &str,
    shared_information: &str,
) -> Result<Vec<u8>, String> {
    let Some(length) = derived_key_len(key_algorithm) else {
        return Err(format!(
            "KeyAlgorithm {key_algorithm} is not valid for a key derived by ECDH key \
             agreement."
        ));
    };
    let Ok(shared_information) = hex::decode(shared_information) else {
        return Err("SharedInformation must be hexadecimal.".to_string());
    };
    let counter_leads = match key_derivation_function {
        KDF_ANSI_X963 => false,
        KDF_NIST_SP800 => true,
        // Unreachable: `KeyDerivationFunction` is a modelled enum, so the centralized
        // request walk refuses a value outside it before this runs. A value the model
        // gains later is refused rather than derived by a function it did not name.
        _ => {
            return Err(format!(
                "KeyDerivationFunction {key_derivation_function} is not valid for ECDH key \
                 agreement."
            ))
        }
    };
    let derivation = Derivation {
        shared_secret,
        shared_information: &shared_information,
        counter_leads,
        length,
    };
    // The modelled `KeyDerivationHashAlgorithm` values, matched exactly, so a hash the
    // model gains later is refused rather than derived under a different one.
    let derived = match key_derivation_hash_algorithm {
        "SHA_256" => derivation.run::<Sha256>(),
        "SHA_384" => derivation.run::<Sha384>(),
        "SHA_512" => derivation.run::<Sha512>(),
        _ => {
            return Err(format!(
                "KeyDerivationHashAlgorithm {key_derivation_hash_algorithm} is not valid for \
                 ECDH key agreement."
            ))
        }
    };
    Ok(derived)
}

/// One run of the single-step derivation: what is hashed, in which order, and how many
/// bytes of key the run produces.
struct Derivation<'a> {
    /// The agreed secret, the `Z` of both standards.
    shared_secret: &'a [u8],
    /// The shared information both parties bind the key to.
    shared_information: &'a [u8],
    /// Whether the block counter precedes the secret (SP 800-56A) rather than following
    /// it (X9.63).
    counter_leads: bool,
    /// How many bytes of derived key the caller needs.
    length: usize,
}

impl Derivation<'_> {
    /// This derivation run under the hash `H`: as many hash blocks as the length needs,
    /// each over the counter, the secret and the shared information in this derivation's
    /// own order, truncated to that length.
    fn run<H: Digest>(&self) -> Vec<u8> {
        let mut derived = Vec::with_capacity(self.length);
        // "a 4 byte, big endian octet string representation of an integer counter,
        // beginning at 1" (ANS X9.63 section 5.6.3, and the same in SP 800-56A): one hash
        // block per counter value until the key is long enough.
        let mut counter: u32 = 1;
        while derived.len() < self.length {
            let mut hash = H::new();
            if self.counter_leads {
                hash.update(counter.to_be_bytes());
                hash.update(self.shared_secret);
            } else {
                hash.update(self.shared_secret);
                hash.update(counter.to_be_bytes());
            }
            hash.update(self.shared_information);
            derived.extend_from_slice(&hash.finalize());
            counter += 1;
        }
        derived.truncate(self.length);
        derived
    }
}

/// How many bytes of key a DERIVED key of `key_algorithm` carries, or `None` when that
/// algorithm names no key an agreement derives.
///
/// The modelled `SymmetricKeyAlgorithm` values
/// (`smithy_query(query="shape",shape="SymmetricKeyAlgorithm")`), named one by one: the
/// TDES and AES entries are the algorithm's own key length, and an HMAC entry is the
/// output length of the hash it selects, which is the key length NIST SP 800-56A derives
/// for a MAC key of that hash. A derived key is as long as its algorithm, which is why
/// this is not [`super::material_len`], whose HMAC entries are the BLOCK length the
/// control plane draws a generated HMAC key at.
fn derived_key_len(key_algorithm: &str) -> Option<usize> {
    let len = match key_algorithm {
        "TDES_2KEY" => 16,
        "TDES_3KEY" => 24,
        "AES_128" => 16,
        "AES_192" => 24,
        "AES_256" => 32,
        "HMAC_SHA224" => 28,
        "HMAC_SHA256" => 32,
        "HMAC_SHA384" => 48,
        "HMAC_SHA512" => 64,
        _ => return None,
    };
    Some(len)
}

#[cfg(test)]
mod tests {
    use super::{derived_key, derived_key_len};

    /// RULE: the derivation is the published single-step KDF, so a key derived here is the
    /// one the standard's own worked example produces.
    ///
    /// The vector is the ANS X9.63 key derivation function with SHA-256 published in the
    /// NIST CAVP ANS X9.63 KDF sample set (shared secret of 24 bytes, no shared
    /// information, a 128-bit derived key).
    #[test]
    fn the_x963_derivation_matches_its_published_vector() {
        let shared_secret =
            hex::decode("96c05619d56c328ab95fe84b18264b08725b85e33fd34f08").expect("hex");
        let derived = derived_key(&shared_secret, "ANSI_X963", "SHA_256", "AES_128", "")
            .expect("the derivation is defined for these parameters");
        assert_eq!(
            hex::encode(&derived),
            "443024c3dae66b95e6f5670601558f71",
            "case {:?}: the X9.63 derivation must produce its published key, got {}",
            "ANSI_X963/SHA_256/AES_128",
            hex::encode(&derived)
        );
    }

    /// RULE: every parameter of the derivation changes the key it produces, and the key is
    /// exactly as long as its own algorithm.
    #[test]
    fn each_parameter_of_the_derivation_selects_its_own_key() {
        let secret = [7u8; 32];
        let base = derived_key(&secret, "ANSI_X963", "SHA_256", "AES_128", "0102")
            .expect("the derivation is defined for these parameters");
        // (case, the parameters that differ from the base derivation)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "the other key derivation function",
                "NIST_SP800",
                "SHA_256",
                "AES_128",
                "0102",
            ),
            (
                "another hash",
                "ANSI_X963",
                "SHA_384",
                "AES_128",
                "0102",
            ),
            (
                "other shared information",
                "ANSI_X963",
                "SHA_256",
                "AES_128",
                "0103",
            ),
            (
                "a longer key",
                "ANSI_X963",
                "SHA_256",
                "AES_256",
                "0102",
            ),
        ];
        for (case, function, hash, key_algorithm, shared_information) in rows {
            let derived = derived_key(&secret, function, hash, key_algorithm, shared_information)
                .expect("the derivation is defined for these parameters");
            assert_eq!(
                derived.len(),
                derived_key_len(key_algorithm).expect("a modelled algorithm"),
                "case {case:?}: a derived key is as long as its own algorithm, got {} bytes",
                derived.len()
            );
            assert_ne!(
                derived,
                base,
                "case {case:?}: a derivation differing in one parameter must derive another \
                 key, got the same {} bytes",
                derived.len()
            );
        }
    }

    /// RULE: a key longer than one hash block is the concatenation of consecutive blocks,
    /// so the first block of a long key is the whole of a short one derived the same way.
    #[test]
    fn a_key_longer_than_one_hash_block_extends_the_shorter_one() {
        let secret = [3u8; 32];
        for function in ["ANSI_X963", "NIST_SP800"] {
            let short = derived_key(&secret, function, "SHA_256", "AES_256", "aabb")
                .expect("the derivation is defined for these parameters");
            let long = derived_key(&secret, function, "SHA_256", "HMAC_SHA512", "aabb")
                .expect("the derivation is defined for these parameters");
            assert_eq!(
                &long[..short.len()],
                &short[..],
                "case {function:?}: the first block of a long key must be the short key, got \
                 {}",
                hex::encode(&long)
            );
        }
    }
}
