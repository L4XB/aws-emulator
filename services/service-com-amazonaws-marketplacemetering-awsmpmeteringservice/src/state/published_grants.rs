// SPDX-License-Identifier: CC0-1.0

//! The grants the metering loop resolves against, as the service that GRANTS them
//! publishes them.
//!
//! Nothing the four metering operations resolve is a resource of this API: the model
//! declares no operation that publishes a product, registers a buyer or grants a
//! licence, so a metering call can only ever READ the three. In AWS all three come out
//! of the PURCHASE — a buyer accepts an AWS Marketplace agreement, which entitles that
//! buyer's account to the product the agreement is for, grants the licence
//! `AgreementEntitlement$licenseArn` names ("the Amazon Resource Name (ARN) of the AWS
//! License Manager license associated with the entitlement"), and mints the
//! `AgreementEntitlement$registrationToken`, "a short-lived token required by acceptors
//! to register their account with the product provider", which is the token the buyer
//! then submits to `ResolveCustomer`.
//!
//! The service that holds the agreement is therefore the one that creates them, and it
//! publishes each grant into the stores that OWN it — the product entitlement into the
//! Marketplace Entitlement Service, the licence into License Manager, and, through this
//! module, the published product, the granted licence and the registration token into
//! this service, which is what the metering loop reads. So the whole loop is reachable
//! from a client that bought the product, and nothing in it depends on a fixture.
//!
//! A publication RESTATES rather than appends, for exactly the licences the publisher
//! names ([`publish_license_grants`]): a grant an agreement no longer makes — cancelled,
//! replaced, renewed or run to its end date — stops being metered, without a second copy
//! of the agreement's own state to keep in step here. What is NOT published stays
//! refused, which is what keeps every modelled refusal of this service reachable: a
//! product nobody published is an `InvalidProductCodeException`, a licence nobody
//! granted an `InvalidLicenseException`, and a token nobody minted an
//! `InvalidTokenException`.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use super::{
    ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState, License,
    PublicKeyEntry, TokenEntry,
};
use crate::ops::types::Metadata;

/// The public-key version the metering key of a published product is registered under.
///
/// `RegisterUsageRequest$PublicKeyVersion` is "Public Key Version provided by Amazon Web
/// Services Marketplace", `@range(min: 1)`, so the first version of a product's key is 1
/// and that is the version a product published here carries. A caller naming any other
/// version names a key nobody published, which stays its own modelled refusal.
pub const PUBLISHED_PUBLIC_KEY_VERSION: i32 = 1;

/// How long the published key version stays current.
///
/// CHOSEN, not cited: AWS publishes no rotation schedule for a product's metering public
/// key. The value is observable only through `RegisterUsageResult$PublicKeyRotationTimestamp`,
/// "(Optional) Only included when public key version has expired" — so a span no emulator
/// run reaches is what says "this key has not been rotated out". The instant is stored when
/// the product is first published and never moved afterwards, so two registrations of one
/// product report the same thing.
pub const PUBLISHED_PUBLIC_KEY_LIFETIME: Duration = Duration::from_secs(365 * 24 * 3600);

/// The most published products this store holds, and the most granted licences.
///
/// CHOSEN, not cited, on the same footing as the other ceilings of this store (see
/// [`super::MAX_METERING_RECORDS`]): a publication is driven by the agreements another
/// service holds, which bounds its own store, and this is what stops the catalog growing
/// without end whatever that publisher does. Past it a grant naming a product or a licence
/// this store does not hold yet is left unpublished and the publisher is told how many
/// grants were taken, so it can publish the rest once the store has room.
pub const MAX_PUBLISHED_GRANTS: usize = 1_024;

/// One grant as this service holds it: the product the buyer may meter usage against, the
/// licence that usage may be metered under, and the registration token the buyer resolves
/// its registration with.
#[derive(Debug, Clone, Default)]
pub struct PublishedGrant {
    /// The product the grant is for, as the `ProductCode` every metering call names it by.
    pub product_code: String,
    /// The dimensions the product may be metered on — "one of the fcp dimension name
    /// provided during the publishing of the product" (`MeterUsageRequest$UsageDimension`),
    /// so these are the product's PUBLISHED dimensions rather than the capacity one buyer
    /// bought: a dimension published once stays published for the product, as a seller's
    /// catalog does, and a later grant adds the dimensions it names to it.
    pub dimensions: Vec<String>,
    /// The buyer's legacy `CustomerIdentifier`, EMPTY for a grant that names none.
    pub customer_identifier: String,
    /// The buyer's AWS account id — digits only, as `CustomerAWSAccountId`'s `^[0-9]+$`
    /// pattern requires. EMPTY for a grant that names none.
    pub customer_aws_account_id: String,
    /// The granted licence's ARN, which is what the grant is keyed and reconciled by.
    pub license_arn: String,
    /// The agreement that granted it, which `ResolveCustomer` reports as
    /// `Metadata$AgreementId` — "the metadata associated with the resolved customer,
    /// including the AgreementId of the Amazon Web Services Marketplace agreement the
    /// customer accepted". EMPTY for a grant that names no agreement, for which the member
    /// is left out.
    pub agreement_id: String,
    /// The registration token the buyer submits to `ResolveCustomer`, EMPTY for a grant
    /// that was minted none (which then resolves through no token).
    pub registration_token: String,
    /// When that token stops resolving, `None` for one that does not expire.
    pub registration_token_expires_at: Option<SystemTime>,
    /// When the licence's activation period began, in epoch seconds.
    pub active_from_secs: i64,
    /// When it ends, in epoch seconds, `None` for a licence with no end.
    pub active_until_secs: Option<i64>,
}

/// Make what this service holds for the licences `licenses` names exactly the grants
/// `grants` now make.
///
/// The one place the three stores a metering call resolves against are written, so the
/// publisher cannot leave them disagreeing: every licence named is dropped with the
/// registration token that resolved through it, each grant is then stored whole — its
/// product published with the dimensions it names and its first metering key version, its
/// licence granted over the agreement's own window, its token resolving to that
/// registration — and each product the publication touched is left entitling exactly the
/// buyers the licences this store now holds for it were granted to. A product itself stays
/// published once published: the catalog is the seller's, and one buyer's agreement ending
/// does not unpublish the product it was for.
///
/// Answers `None` when `engine` is not the shared [`::engine::InMemoryEngine`] (so there is
/// no store to publish into), otherwise how many of `grants` were stored — fewer than were
/// offered only when [`MAX_PUBLISHED_GRANTS`] is reached.
pub fn publish_license_grants<Eng, I>(
    engine: &Eng,
    licenses: &BTreeSet<String>,
    grants: I,
) -> Option<usize>
where
    Eng: Send + Sync + 'static,
    I: IntoIterator<Item = PublishedGrant>,
{
    let state = super::service_state(engine)?;
    let mut store = state.lock();

    // Which products this publication has to settle the entitled buyers of: those the
    // withdrawn licences named as well as those these grants name, so a buyer whose grant
    // is gone stops being entitled to the product it was for.
    let mut touched: BTreeSet<String> = BTreeSet::new();
    for license_arn in licenses {
        if let Some(withdrawn) = store.licenses.remove(license_arn) {
            touched.insert(withdrawn.product_code);
        }
        store
            .registration_tokens
            .retain(|_, token| token.license_arn.as_deref() != Some(license_arn.as_str()));
    }

    let mut published = 0;
    for grant in grants {
        // Each grant is one licence, and at most one product the catalog did not hold
        // yet, so the ceiling is read against both stores before anything of it is
        // written: a grant that does not fit is left for a later publication whole.
        let fresh_product = !store.products.contains_key(&grant.product_code);
        if store.licenses.len() >= MAX_PUBLISHED_GRANTS
            || (fresh_product && store.products.len() >= MAX_PUBLISHED_GRANTS)
        {
            break;
        }
        let product = store.products.entry(grant.product_code.clone()).or_default();
        product.dimensions.extend(grant.dimensions.iter().cloned());
        product
            .public_key_versions
            .entry(PUBLISHED_PUBLIC_KEY_VERSION)
            .or_insert_with(|| PublicKeyEntry {
                rotation_timestamp: SystemTime::now() + PUBLISHED_PUBLIC_KEY_LIFETIME,
            });
        store.licenses.insert(
            grant.license_arn.clone(),
            License {
                product_code: grant.product_code.clone(),
                customer_aws_account_id: grant.customer_aws_account_id.clone(),
                customer_identifier: grant.customer_identifier.clone(),
                active_from_secs: grant.active_from_secs,
                active_until_secs: grant.active_until_secs,
            },
        );
        if !grant.registration_token.is_empty() {
            store.registration_tokens.insert(
                grant.registration_token.clone(),
                TokenEntry {
                    customer_identifier: grant.customer_identifier.clone(),
                    customer_aws_account_id: grant.customer_aws_account_id.clone(),
                    product_code: grant.product_code.clone(),
                    license_arn: Some(grant.license_arn.clone()),
                    metadata: (!grant.agreement_id.is_empty()).then(|| Metadata {
                        agreement_id: Some(grant.agreement_id.clone()),
                    }),
                    expires_at: grant.registration_token_expires_at,
                },
            );
        }
        touched.insert(grant.product_code.clone());
        published += 1;
    }

    for product_code in touched {
        settle_entitled_customers(&mut store, &product_code);
    }
    Some(published)
}

/// Leave the published product `product_code` entitling exactly the buyers the licences
/// this store now holds for it were granted to, in every form those licences name them by.
///
/// A buyer is entitled to a product because a licence grants it: "Ensure the LicenseArn is
/// valid, matches the customer, and usage is within the license activation period"
/// (`InvalidLicenseException`), so the licences a publication leaves behind are what says
/// who may be metered for the product — a buyer whose last licence for it is gone is no
/// longer entitled, and `CustomerNotEntitledException` is what a metering call for that
/// buyer gets again.
fn settle_entitled_customers(store: &mut MeteringState, product_code: &str) {
    let buyers: BTreeSet<String> = store
        .licenses
        .values()
        .filter(|license| license.product_code == product_code)
        .flat_map(|license| {
            [
                license.customer_aws_account_id.clone(),
                license.customer_identifier.clone(),
            ]
        })
        .filter(|form| !form.is_empty())
        .collect();
    if let Some(product) = store.products.get_mut(product_code) {
        product.entitled_customers = buyers;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    /// A buyer's account id, digits only as `CustomerAWSAccountId` requires.
    const BUYER_ACCOUNT: &str = "315241236658";
    /// A second buyer of the same product, so a grant withdrawn for one leaves the other.
    const OTHER_ACCOUNT: &str = "408211309955";

    /// A product code of the shape AWS Marketplace product codes take.
    const PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";

    /// One grant row and what the rule says this store then holds for it.
    struct Row {
        case: &'static str,
        grant: PublishedGrant,
    }

    /// A grant naming `license_arn`, for `product_code`, granted to `account`.
    fn grant(license_arn: &str, product_code: &str, account: &str) -> PublishedGrant {
        PublishedGrant {
            product_code: product_code.to_string(),
            dimensions: vec!["Users".to_string()],
            customer_identifier: String::new(),
            customer_aws_account_id: account.to_string(),
            license_arn: license_arn.to_string(),
            agreement_id: "agmt-3kd82ha0zq1".to_string(),
            registration_token: format!("token-for-{license_arn}"),
            registration_token_expires_at: None,
            active_from_secs: 1_700_000_000,
            active_until_secs: None,
        }
    }

    /// The rows the publication rule generalises over: how many dimensions a grant
    /// publishes, whether its licence has an end, which forms it names its buyer by,
    /// whether a token was minted for it and whether that token has an expiry.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "one dimension, open-ended licence, account id only",
                grant: grant("arn:aws:license-manager:us-east-1:315241236658:license/l-1", PRODUCT, BUYER_ACCOUNT),
            },
            Row {
                case: "several dimensions and an end date",
                grant: PublishedGrant {
                    dimensions: vec![
                        "Users".to_string(),
                        "Storage".to_string(),
                        "DataTransfer".to_string(),
                    ],
                    active_until_secs: Some(1_900_000_000),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:315241236658:license/l-2",
                        "prod-emulatorsaas",
                        BUYER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "no dimension published at all",
                grant: PublishedGrant {
                    dimensions: Vec::new(),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:315241236658:license/l-3",
                        "prod-emulatorami",
                        BUYER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "a buyer named in both forms, with an expiring token",
                grant: PublishedGrant {
                    customer_identifier: "Lp8TgKBdc2w".to_string(),
                    registration_token_expires_at: Some(
                        SystemTime::now() + Duration::from_secs(1800),
                    ),
                    ..grant(
                        "arn:aws:license-manager:us-east-1:408211309955:license/l-4",
                        "prod-emulatorcontainer",
                        OTHER_ACCOUNT,
                    )
                },
            },
            Row {
                case: "a second buyer of a product already published, with no token",
                grant: PublishedGrant {
                    registration_token: String::new(),
                    dimensions: vec!["Hosts".to_string()],
                    ..grant(
                        "arn:aws:license-manager:us-east-1:408211309955:license/l-5",
                        PRODUCT,
                        OTHER_ACCOUNT,
                    )
                },
            },
        ]
    }

    /// Every licence ARN a set of grants names.
    fn license_set(grants: &[PublishedGrant]) -> BTreeSet<String> {
        grants
            .iter()
            .map(|grant| grant.license_arn.clone())
            .collect()
    }

    /// The grants a set of rows makes.
    fn grants_of(rows: &[Row]) -> Vec<PublishedGrant> {
        rows.iter().map(|row| row.grant.clone()).collect()
    }

    /// An engine the publication writes into, and the rows published into it — the SAME
    /// rows the assertions read, so a row carrying an instant is compared against what
    /// was published rather than against a second reading of the clock.
    fn published() -> (Arc<::engine::InMemoryEngine>, Vec<Row>) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let rows = rows();
        let grants = grants_of(&rows);
        let taken = publish_license_grants(&*engine, &license_set(&grants), grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "publishing every grant must store every grant, got {taken:?}"
        );
        (engine, rows)
    }

    #[test]
    fn a_published_grant_is_what_the_metering_loop_resolves() {
        let (engine, rows) = published();
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let store = state.lock();

        for row in rows {
            let case = row.case;
            let grant = row.grant;

            let product = store
                .products
                .get(&grant.product_code)
                .unwrap_or_else(|| panic!("case {case:?}: the product must be published"));
            for dimension in &grant.dimensions {
                assert!(
                    product.dimensions.contains(dimension),
                    "case {case:?}: expected the dimension {dimension:?} published, got {:?}",
                    product.dimensions
                );
            }
            assert!(
                product
                    .entitled_customers
                    .contains(&grant.customer_aws_account_id),
                "case {case:?}: expected the buyer {:?} entitled, got {:?}",
                grant.customer_aws_account_id,
                product.entitled_customers
            );
            assert_eq!(
                product
                    .public_key_versions
                    .keys()
                    .copied()
                    .collect::<Vec<i32>>(),
                vec![PUBLISHED_PUBLIC_KEY_VERSION],
                "case {case:?}: a published product carries its first metering key version, got {:?}",
                product.public_key_versions
            );
            assert!(
                product
                    .public_key_versions
                    .get(&PUBLISHED_PUBLIC_KEY_VERSION)
                    .is_some_and(|key| key.rotation_timestamp > SystemTime::now()),
                "case {case:?}: the published key version has not been rotated out, got {:?}",
                product.public_key_versions
            );

            let license = store
                .licenses
                .get(&grant.license_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the licence must be granted"));
            assert_eq!(
                license.product_code, grant.product_code,
                "case {case:?}: the licence names the product it grants, got {license:?}"
            );
            assert!(
                license.names_customer(super::super::CustomerIdentity::new(
                    Some(grant.customer_identifier.as_str()),
                    Some(grant.customer_aws_account_id.as_str()),
                )),
                "case {case:?}: the licence names the buyer it was granted to, got {license:?}"
            );
            assert!(
                license.active_at(grant.active_from_secs),
                "case {case:?}: the licence is active from the instant it was granted, got {license:?}"
            );
            assert!(
                !license.active_at(grant.active_from_secs - 1),
                "case {case:?}: usage before the activation period is outside it, got {license:?}"
            );
            if let Some(active_until) = grant.active_until_secs {
                assert!(
                    license.active_at(active_until) && !license.active_at(active_until + 1),
                    "case {case:?}: the activation period ends with the agreement, got {license:?}"
                );
            }

            match store.registration_tokens.get(&grant.registration_token) {
                Some(token) => {
                    assert!(
                        !grant.registration_token.is_empty(),
                        "case {case:?}: no token was minted, so none may resolve"
                    );
                    assert_eq!(
                        (
                            token.product_code.as_str(),
                            token.license_arn.as_deref(),
                            token.customer_aws_account_id.as_str(),
                            token
                                .metadata
                                .as_ref()
                                .and_then(|metadata| metadata.agreement_id.as_deref()),
                            token.expires_at,
                        ),
                        (
                            grant.product_code.as_str(),
                            Some(grant.license_arn.as_str()),
                            grant.customer_aws_account_id.as_str(),
                            Some(grant.agreement_id.as_str()),
                            grant.registration_token_expires_at,
                        ),
                        "case {case:?}: the token resolves to the grant it was minted for, got {token:?}"
                    );
                }
                None => assert!(
                    grant.registration_token.is_empty(),
                    "case {case:?}: the token the grant was minted with must resolve"
                ),
            }
        }
    }

    #[test]
    fn publishing_the_same_grants_again_writes_the_same_store() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let before = format!("{:?}", *state.lock());
        let taken = publish_license_grants(&*engine, &license_set(&grants), grants.clone());
        assert_eq!(
            taken,
            Some(grants.len()),
            "republishing stores every grant again, got {taken:?}"
        );
        assert_eq!(
            format!("{:?}", *state.lock()),
            before,
            "case republished: a publication of the same grants leaves the same store"
        );
    }

    #[test]
    fn a_grant_the_publisher_no_longer_makes_stops_being_metered() {
        let (engine, rows) = published();
        let grants = grants_of(&rows);
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");

        // The whole set is restated, with the two grants of the FIRST product reduced to
        // the second buyer's: the first buyer's agreement is no longer making its grant.
        let withdrawn = grants[0].clone();
        let kept: Vec<PublishedGrant> = grants
            .iter()
            .filter(|grant| grant.license_arn != withdrawn.license_arn)
            .cloned()
            .collect();
        let taken = publish_license_grants(&*engine, &license_set(&grants), kept.clone());
        assert_eq!(
            taken,
            Some(kept.len()),
            "the restated publication stores the grants still made, got {taken:?}"
        );

        let store = state.lock();
        assert!(
            !store.licenses.contains_key(&withdrawn.license_arn),
            "case withdrawn: the licence is no longer granted, got {:?}",
            store.licenses.keys().collect::<Vec<&String>>()
        );
        assert!(
            !store
                .registration_tokens
                .contains_key(&withdrawn.registration_token),
            "case withdrawn: the token that resolved through it no longer resolves"
        );
        let product = store
            .products
            .get(&withdrawn.product_code)
            .expect("case withdrawn: the product stays published");
        assert!(
            !product
                .entitled_customers
                .contains(&withdrawn.customer_aws_account_id),
            "case withdrawn: the buyer is no longer entitled, got {:?}",
            product.entitled_customers
        );
        assert!(
            product.entitled_customers.contains(OTHER_ACCOUNT),
            "case withdrawn: the other buyer of the product keeps its entitlement, got {:?}",
            product.entitled_customers
        );
        assert!(
            product.dimensions.contains("Users"),
            "case withdrawn: a published dimension stays published, got {:?}",
            product.dimensions
        );
        for grant in &kept {
            assert!(
                store.licenses.contains_key(&grant.license_arn),
                "case withdrawn: the licences still granted are untouched, got {:?}",
                store.licenses.keys().collect::<Vec<&String>>()
            );
        }
    }

    #[test]
    fn the_catalog_a_publication_grows_is_bounded() {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let offered: Vec<PublishedGrant> = (0..MAX_PUBLISHED_GRANTS + 8)
            .map(|index| {
                grant(
                    &format!("arn:aws:license-manager:us-east-1:315241236658:license/l-{index}"),
                    &format!("prod-bounded{index}"),
                    BUYER_ACCOUNT,
                )
            })
            .collect();
        let taken = publish_license_grants(&*engine, &license_set(&offered), offered.clone());
        assert_eq!(
            taken,
            Some(MAX_PUBLISHED_GRANTS),
            "case over the ceiling: only what fits is published, got {taken:?}"
        );
        let state = super::super::service_state(&*engine).expect("the shared engine holds a store");
        let store = state.lock();
        assert_eq!(
            (store.products.len(), store.licenses.len()),
            (MAX_PUBLISHED_GRANTS, MAX_PUBLISHED_GRANTS),
            "case over the ceiling: neither store grows past it, got {} products and {} licences",
            store.products.len(),
            store.licenses.len()
        );
    }
}
