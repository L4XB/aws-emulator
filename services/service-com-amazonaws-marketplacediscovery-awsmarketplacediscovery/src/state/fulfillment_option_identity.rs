// SPDX-License-Identifier: CC0-1.0

//! The identifier this catalog ISSUES for one fulfillment option of a product.
//!
//! `SaasFulfillmentOption$fulfillmentOptionId` — and the member of the same name on every
//! other arm of the `FulfillmentOption` union — is "[t]he unique identifier of the
//! fulfillment option"
//! (`smithy_query(query="shape",shape="SaasFulfillmentOption,FulfillmentOption")`), and no
//! operation of this service takes one as input: a caller never names a fulfillment option,
//! it reads the one the service issued. So the identifier is the service's own handle for
//! that option and carries nothing else — not the product it fulfils, whose id the response
//! reports in `productId`, and not the route it delivers, which the option reports in
//! `fulfillmentOptionType`. An identifier that spelled either of them would let a client
//! read one record's identity out of another record's id, and a client that persisted it
//! would be holding a value that claims a relationship the service does not publish.
//!
//! Minted exactly the way the catalog mints its `categoryId`s ([`super::category_id`]): a
//! name-based identifier over the catalog's own key for the option, so it is opaque yet the
//! same on every boot and for every read — which is what lets the option's buyer-facing
//! pages be published under it ([`super::saas_fulfillment`]) and a client persist it.

/// The namespace the catalog mints its fulfillment-option identifiers in: one fixed
/// identifier of its own, distinct from the namespace its categories are minted in, so two
/// kinds of record can never be issued the same identifier.
const FULFILLMENT_OPTION_ID_NAMESPACE: ::uuid::Uuid =
    ::uuid::Uuid::from_u128(0x2c7a_51e6_43bd_4f08_9ad2_61c4_7e39_0b85);

/// The prefix a fulfillment option's identifier carries, which is the only part of it a
/// client can read anything from: that the value identifies a fulfillment option.
const FULFILLMENT_OPTION_ID_PREFIX: &str = "fo-";

/// How many digits of the minted identifier the issued id carries after its prefix.
///
/// The whole digest would do as well; this is the width AWS Marketplace issues these ids at,
/// and it leaves the value far too wide for two options of this catalog to collide.
const ISSUED_DIGITS: usize = 13;

/// The identifier this catalog issues for the fulfillment option it holds under
/// `catalog_key`.
///
/// `catalog_key` is the catalog's OWN key for the option — the record block it was seeded in
/// and the route it delivers — and never reaches the wire: it is the digest's input, exactly
/// as a taxonomy key is the input of the identifier a category is issued. Two options of one
/// product, and two options of two products, therefore carry unrelated identifiers, while
/// one option carries the same identifier on every read and after a restart.
pub(crate) fn issued_fulfillment_option_id(catalog_key: &str) -> String {
    let minted = ::uuid::Uuid::new_v5(&FULFILLMENT_OPTION_ID_NAMESPACE, catalog_key.as_bytes())
        .simple()
        .to_string();
    format!(
        "{FULFILLMENT_OPTION_ID_PREFIX}{}",
        &minted[..ISSUED_DIGITS.min(minted.len())]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// RULE: the identifier the catalog issues for a fulfillment option is opaque — it
    /// carries no part of the key the catalog holds the option under, so neither the product
    /// the option fulfils nor the route it delivers can be read out of it — and the same key
    /// is always issued the same identifier.
    ///
    /// Rows: keys spanning what a catalog key varies — the record block, the slug of the
    /// product, and the route — including two routes of one product and one route of two
    /// products.
    #[test]
    fn an_issued_identifier_carries_nothing_of_the_record_it_names() {
        let keys = [
            "0001-analytics-saas",
            "0002-analytics-api",
            "0101-aurora-linux-hardened-amazon-machine-image",
            "0101-aurora-linux-hardened-ec2-image-builder-component",
            "0227-structured-data-ml-service-saas",
            "0228-structured-data-ml-service-saas",
        ];
        let mut issued: BTreeMap<String, &str> = BTreeMap::new();
        for key in keys {
            let id = issued_fulfillment_option_id(key);
            assert_eq!(
                id,
                issued_fulfillment_option_id(key),
                "case {key}: one key must always be issued the same identifier"
            );
            assert!(
                id.starts_with(FULFILLMENT_OPTION_ID_PREFIX),
                "case {key}: an issued identifier names what it identifies, got {id:?}"
            );
            let digits = &id[FULFILLMENT_OPTION_ID_PREFIX.len()..];
            assert_eq!(
                digits.len(),
                ISSUED_DIGITS,
                "case {key}: an issued identifier carries {ISSUED_DIGITS} digits, got {id:?}"
            );
            assert!(
                digits.bytes().all(|byte| byte.is_ascii_alphanumeric()),
                "case {key}: an issued identifier is one path-safe segment, got {id:?}"
            );
            // Each word of the key: a part short enough to turn up in a digest by chance
            // (a two- or three-character fragment) says nothing about where it came from,
            // so the assertion is made on the words that identify the record.
            for part in key.split('-').filter(|part| part.len() >= 4) {
                assert!(
                    !digits.contains(part),
                    "case {key}: the identifier must carry no part of the catalog's own key, \
                     got {part:?} in {id:?}"
                );
            }
            if let Some(held) = issued.insert(id.clone(), key) {
                panic!("case {key}: {held} is already issued {id}");
            }
        }
    }
}
