// SPDX-License-Identifier: CC0-1.0

//! Which of this service's key specs and key-pair specs are offered in the Region a
//! request was signed for.
//!
//! # The rule
//!
//! A spec the service offers in one PARTITION alone, or in every partition but one, is
//! refused in every Region outside it, with the modelled `UnsupportedOperationException` —
//! "the request was rejected because a specified parameter is not supported" — naming the
//! MEMBER that carried it and the spec, and nothing is generated or created. Neither the
//! pair nor the key is a resource the account holds yet, so the refusal is a property of
//! the Region the request was signed for ([`super::request_region`]) and of the spec alone:
//! it needs no state, and the same request reaches a key or a pair through a Region of a
//! partition that offers it.
//!
//! The specs that are partitioned are the ones their own documentation confines, and no
//! other gains a row here:
//!
//! * `SM2`, the key pair of GM/T 0003-2012, is offered in the China Regions ALONE — "in
//!   China Regions, you can also choose an SM2 data key pair"
//!   (`smithy_query(query="doc",shape="GenerateDataKeyPair")`, and the same sentence on
//!   `GenerateDataKeyPairWithoutPlaintext`) and "`SM2` (China Regions only)"
//!   (`smithy_query(query="doc",shape="CreateKeyRequest",member="KeySpec")`);
//! * the ML-KEM key specs are offered in every Region EXCEPT those: "the ML-KEM key specs
//!   are not available in China Regions" (same member).
//!
//! The two members are decided apart because each states its own sentence and each names
//! itself in the refusal: [`unoffered_data_key_pair_spec`] for the `DataKeyPairSpec` of a
//! pair those two operations generate and forget, [`unoffered_key_spec`] for the `KeySpec`
//! of a KMS key this service would hold.

/// The Region prefix of the China partition, which is the partition `SM2` is offered in.
///
/// A Region name opens with its partition's prefix, so this is what distinguishes a Region
/// of that partition from every other one.
const CHINA_REGION_PREFIX: &str = "cn-";

/// The `DataKeyPairSpec` values offered in the China Regions ALONE (see the module docs).
pub const CHINA_ONLY_DATA_KEY_PAIR_SPECS: &[&str] = &["SM2"];

/// The `KeySpec` values offered in the China Regions ALONE (see the module docs).
pub const CHINA_ONLY_KEY_SPECS: &[&str] = &["SM2"];

/// The `KeySpec` values offered in every Region EXCEPT the China Regions (see the module
/// docs).
pub const KEY_SPECS_OUTSIDE_CHINA: &[&str] = &["ML_KEM_512", "ML_KEM_768", "ML_KEM_1024"];

/// Whether `region` is one of the China Regions, the partition the specs above are offered
/// in or withheld from.
#[must_use]
pub fn is_china_region(region: &str) -> bool {
    region.starts_with(CHINA_REGION_PREFIX)
}

/// Why a KMS key of `key_spec` cannot be created in `region`, or `None` when that Region
/// offers the spec — which every Region does for every spec with no row above.
///
/// The sentence names the member and the value the request carried, so a caller is told
/// which of its parameters the Region does not offer, exactly as the data-key-pair member's
/// own refusal does ([`unoffered_data_key_pair_spec`]).
#[must_use]
pub fn unoffered_key_spec(region: &str, key_spec: &str) -> Option<String> {
    let in_china = is_china_region(region);
    let unoffered = (CHINA_ONLY_KEY_SPECS.contains(&key_spec) && !in_china)
        || (KEY_SPECS_OUTSIDE_CHINA.contains(&key_spec) && in_china);
    unoffered.then(|| format!("KeySpec {key_spec} is not supported in this Region"))
}

/// Why `key_pair_spec` cannot be generated in `region`, or `None` when that Region offers
/// it — which every Region does for every spec with no row above.
///
/// The sentence names the member and the value the request carried, so a caller is told
/// which of its parameters the Region does not offer.
#[must_use]
pub fn unoffered_data_key_pair_spec(region: &str, key_pair_spec: &str) -> Option<String> {
    let offered_in_china_alone = CHINA_ONLY_DATA_KEY_PAIR_SPECS.contains(&key_pair_spec);
    (offered_in_china_alone && !is_china_region(region))
        .then(|| format!("DataKeyPairSpec {key_pair_spec} is not supported in this Region"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spec offered in the China Regions alone is refused in every other Region, and the
    /// sentence names the member and the spec; every other spec is offered everywhere.
    #[test]
    fn a_china_only_spec_is_offered_in_the_china_regions_alone() {
        // (case, Region, spec, whether that Region offers it)
        let cases: [(&str, &str, &str, bool); 8] = [
            ("a China Region", "cn-north-1", "SM2", true),
            ("the other China Region", "cn-northwest-1", "SM2", true),
            ("a commercial Region", "us-east-1", "SM2", false),
            ("another commercial Region", "eu-west-1", "SM2", false),
            // A Region whose name merely CONTAINS the prefix is not in that partition.
            ("a Region named after a country", "us-cn-1", "SM2", false),
            ("an RSA pair in a commercial Region", "us-east-1", "RSA_2048", true),
            ("an ECC pair in a commercial Region", "us-west-2", "ECC_NIST_P256", true),
            ("an RSA pair in a China Region", "cn-north-1", "RSA_4096", true),
        ];

        for (case, region, spec, offered) in cases {
            let refusal = unoffered_data_key_pair_spec(region, spec);
            assert_eq!(
                refusal.is_none(),
                offered,
                "case {case:?}: expected offered={offered}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message,
                    format!("DataKeyPairSpec {spec} is not supported in this Region"),
                    "case {case:?}: the sentence must name the member and the spec, got \
                     {message:?}"
                );
            }
        }
    }

    /// The same rule over a KMS key's own `KeySpec`, which is confined in BOTH directions:
    /// the rows span a spec offered in the China Regions alone, the specs offered
    /// everywhere but there, and specs no documentation confines, each in a Region of both
    /// partitions.
    #[test]
    fn a_partitioned_key_spec_is_offered_in_the_partition_its_doc_names() {
        // (case, Region, spec, whether that Region offers it)
        let cases: [(&str, &str, &str, bool); 10] = [
            ("SM2 in a China Region", "cn-north-1", "SM2", true),
            ("SM2 in the other China Region", "cn-northwest-1", "SM2", true),
            ("SM2 in a commercial Region", "us-east-1", "SM2", false),
            ("SM2 in another commercial Region", "eu-west-1", "SM2", false),
            // A Region whose name merely CONTAINS the prefix is not in that partition.
            ("SM2 in a Region named after a country", "us-cn-1", "SM2", false),
            ("ML-KEM in a commercial Region", "us-west-2", "ML_KEM_768", true),
            ("the largest ML-KEM in a China Region", "cn-north-1", "ML_KEM_1024", false),
            ("the smallest ML-KEM in a China Region", "cn-north-1", "ML_KEM_512", false),
            ("a symmetric key in a China Region", "cn-north-1", "SYMMETRIC_DEFAULT", true),
            ("an HMAC key in a commercial Region", "us-east-1", "HMAC_256", true),
        ];

        for (case, region, spec, offered) in cases {
            let refusal = unoffered_key_spec(region, spec);
            assert_eq!(
                refusal.is_none(),
                offered,
                "case {case:?}: expected offered={offered}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message,
                    format!("KeySpec {spec} is not supported in this Region"),
                    "case {case:?}: the sentence must name the member and the spec, got \
                     {message:?}"
                );
            }
        }
    }
}
