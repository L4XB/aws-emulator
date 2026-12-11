// SPDX-License-Identifier: CC0-1.0

//! What the SELLER of a catalog record publishes beside it: the support and instruction
//! resources the record carries, and the engagements it offers a buyer.
//!
//! Both sets belong to the seller rather than to the shape of the catalog: `ResourceType`
//! declares `MANUFACTURER_SUPPORT` ("Support information from the seller") and
//! `MANUFACTURER_INSTRUCTIONS` ("Usage instructions from the seller"), and a
//! `SellerEngagement` is "[a] way you can engage with the seller of a product"
//! (`smithy_query(query="shape",shape="ResourceType,SellerEngagement")`). So the catalog holds
//! what each seller publishes HERE, once per seller profile, and a record restates the set its
//! own seller publishes.
//!
//! That is what keeps the two REQUIRED enums of a `Resource` readable off the stored resource.
//! Sellers do not publish the same channels: one answers support on a mailbox and a telephone
//! line, one takes it through a support portal it publishes a page for, one publishes its
//! documentation and no support contact at all — so `resourceType` and `contentType` are
//! properties of the stored resource, not of its position in a list every record repeats. A
//! client that branches on `contentType` to render a `mailto:`, a `tel:` or an anchor, or on
//! `resourceType` to file a support contact apart from usage instructions, therefore reads what
//! the record holds.
//!
//! The same holds for an engagement: a seller that takes no engagement request through the
//! marketplace publishes none, and the record's `sellerEngagements` — required, `@length ..100`
//! — is then the empty list rather than a form nothing stands behind.
//!
//! A seller's COMPLIANCE DOCUMENTS belong here for the same reason: `sellerComplianceDocuments`
//! is "[c]ompliance documents provided by the seller"
//! (`smithy_query(query="shape",shape="GetOfferOutput")`), so the catalog holds them once per
//! seller profile and every offer whose seller of record published them reports the same set,
//! while an offer of a seller that publishes none reports no map at all.

use super::*;

/// The format one resource's content is in, which is what `Resource$contentType` ("[t]he
/// format of the resource content, such as a URL, email address, or text") reports: the format
/// a resource declares follows what its content IS.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ResourceContent {
    /// The support mailbox the record is answered on: an `EMAIL` resource.
    Mailbox,
    /// The support telephone line the record is answered on: a `PHONE_NUMBER` resource.
    TelephoneLine,
    /// A page the seller publishes for the record, which this emulator serves itself
    /// ([`catalog_pages`]): a `LINK` resource, stored as that page's path so the read that
    /// reports it stamps the answering request's own authority on it.
    Page(CatalogPageKind),
    /// Text the seller publishes for a client to render as it stands: an `OTHER` resource.
    Text(&'static str),
}

impl ResourceContent {
    /// The `ResourceContentType` of a resource carrying this content.
    fn content_type(self) -> &'static str {
        match self {
            Self::Mailbox => "EMAIL",
            Self::TelephoneLine => "PHONE_NUMBER",
            Self::Page(_) => "LINK",
            Self::Text(_) => "OTHER",
        }
    }

    /// This content as the record for `record` stores it: the record's own support contact,
    /// the path of the page this emulator serves for it, or the seller's text verbatim.
    fn stored(self, contacts: &SellerContacts<'_>, record: &str) -> String {
        match self {
            Self::Mailbox => contacts.support_email.to_string(),
            Self::TelephoneLine => contacts.support_phone.to_string(),
            Self::Page(kind) => catalog_page_path(kind, record),
            Self::Text(text) => text.to_string(),
        }
    }
}

/// One resource a seller publishes for its records.
pub(crate) struct ResourceSeed {
    /// `Resource$resourceType`: whether the resource is support information from the seller or
    /// usage instructions from it. Stated per resource, because that is what the resource IS.
    resource_type: &'static str,
    /// The content the resource carries, which decides its `contentType`.
    content: ResourceContent,
    /// `Resource$displayName`, "[a]n optional human-readable label for the resource": the
    /// label the seller publishes it under.
    display_name: &'static str,
}

/// The contact details of ONE record, which a resource of its seller's that names a contact
/// carries: the two channels the catalog holds per record.
pub(crate) struct SellerContacts<'a> {
    /// The support mailbox of this record, an `EMAIL` resource's value.
    pub support_email: &'a str,
    /// The support telephone line of this record, a `PHONE_NUMBER` resource's value.
    pub support_phone: &'a str,
}

/// A seller that answers support on a mailbox and a telephone line, and publishes its
/// documentation beside the steps a buyer starts with.
const MAILBOX_AND_LINE: &[ResourceSeed] = &[
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Mailbox,
        display_name: "Support email",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::TelephoneLine,
        display_name: "Support telephone",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        content: ResourceContent::Page(CatalogPageKind::Documentation),
        display_name: "Documentation",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        // Instruction text rather than an address: `OTHER` is the content type of a resource a
        // client RENDERS, so it names no page and points a buyer at the documentation resource
        // beside it.
        content: ResourceContent::Text(
            "Subscribe, then follow the getting-started steps in the documentation this record \
             links.",
        ),
        display_name: "Getting started",
    },
];

/// A seller that takes support through the portal it publishes for a record, and publishes its
/// documentation there: its support resource is a `LINK` rather than a contact to dial.
const SUPPORT_PORTAL: &[ResourceSeed] = &[
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Page(CatalogPageKind::SupportPortal),
        display_name: "Support portal",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        content: ResourceContent::Page(CatalogPageKind::Documentation),
        display_name: "Documentation",
    },
];

/// A seller that publishes a support portal AND answers a mailbox, with its documentation and
/// the steps a buyer starts with.
const PORTAL_AND_MAILBOX: &[ResourceSeed] = &[
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Page(CatalogPageKind::SupportPortal),
        display_name: "Support portal",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Mailbox,
        display_name: "Support email",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        content: ResourceContent::Page(CatalogPageKind::Documentation),
        display_name: "Documentation",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        content: ResourceContent::Text(
            "Subscribe, then follow the getting-started steps in the documentation this record \
             links.",
        ),
        display_name: "Getting started",
    },
];

/// A seller that answers a telephone line and states in text when it is answered: support
/// information a client renders rather than dereferences.
const LINE_AND_HOURS: &[ResourceSeed] = &[
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::TelephoneLine,
        display_name: "Support telephone",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Text(
            "The support line is answered between 09:00 and 18:00 in the buyer's own business \
             hours, every working day.",
        ),
        display_name: "Support hours",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_INSTRUCTIONS",
        content: ResourceContent::Page(CatalogPageKind::Documentation),
        display_name: "Documentation",
    },
];

/// A seller that answers support on every channel it has — the portal it publishes for a
/// record, a mailbox and a telephone line — and publishes no usage instructions at all, so a
/// record of its own carries no `MANUFACTURER_INSTRUCTIONS` resource and a client looking for
/// one finds none.
const SUPPORT_CHANNELS_ONLY: &[ResourceSeed] = &[
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Page(CatalogPageKind::SupportPortal),
        display_name: "Support portal",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::Mailbox,
        display_name: "Support email",
    },
    ResourceSeed {
        resource_type: "MANUFACTURER_SUPPORT",
        content: ResourceContent::TelephoneLine,
        display_name: "Support telephone",
    },
];

/// A seller that publishes its documentation and no support contact at all: the record then
/// carries one resource, and a client branching on a support contact finds none to render.
const DOCUMENTATION_ONLY: &[ResourceSeed] = &[ResourceSeed {
    resource_type: "MANUFACTURER_INSTRUCTIONS",
    content: ResourceContent::Page(CatalogPageKind::Documentation),
    display_name: "Documentation",
}];

/// One compliance document a seller publishes, and the country whose regime requires it.
///
/// `SellerComplianceDocument` is "[a] tax or regulatory compliance document that the seller
/// provides", keyed in `SellerComplianceDocumentMap` by a `CountryCode`
/// (`smithy_query(query="shape",shape="SellerComplianceDocument,SellerComplianceDocumentMap")`),
/// so the country is part of what the seller publishes rather than a property of the read.
pub(crate) struct ComplianceDocumentSeed {
    /// The `CountryCode` the document is published under: the two-letter code of the country
    /// whose regime requires it.
    country_code: &'static str,
    /// `SellerComplianceDocument$documentType`, a `SellerComplianceDocumentType` value.
    document_type: &'static str,
    /// `SellerComplianceDocument$displayName`, "[t]he document name": the label the seller
    /// publishes the document under.
    display_name: &'static str,
}

/// The documents a seller established in India publishes for a buyer's tax team: every
/// `SellerComplianceDocumentType` the model declares, each named as the Indian regime names it.
///
/// Source: the `SellerComplianceDocumentType` enum
/// (`smithy_query(query="shape",shape="SellerComplianceDocumentType")`, generated as
/// `SELLER_COMPLIANCE_DOCUMENT_TYPE_VALUES`).
const INDIAN_TAX_DOCUMENTS: &[ComplianceDocumentSeed] = &[
    ComplianceDocumentSeed {
        country_code: "IN",
        document_type: "IN_TAX_RESIDENCY_CERTIFICATE",
        display_name: "Tax residency certificate",
    },
    ComplianceDocumentSeed {
        country_code: "IN",
        document_type: "IN_NO_PERMANENT_ESTABLISHMENT_DECLARATION",
        display_name: "No permanent establishment declaration",
    },
    ComplianceDocumentSeed {
        country_code: "IN",
        document_type: "IN_FORM_41",
        display_name: "Form 41",
    },
];

/// What a seller publishes that files only the certificate of its tax residency, so the
/// catalog holds a one-document country list beside a longer one.
const TAX_RESIDENCY_ONLY: &[ComplianceDocumentSeed] = &[ComplianceDocumentSeed {
    country_code: "IN",
    document_type: "IN_TAX_RESIDENCY_CERTIFICATE",
    display_name: "Tax residency certificate",
}];

/// What one seller of this catalog publishes for the records it published.
pub(crate) struct SellerPublishing {
    /// The `sellerProfileId` of the seller, which is how a record names it.
    seller_profile_id: &'static str,
    /// The resources a record of this seller carries, in the order it reports them.
    resources: &'static [ResourceSeed],
    /// The `SellerEngagementType`s this seller offers a buyer of its records, each published
    /// as the form this emulator serves for the record ([`engagement_page`]). A seller that
    /// takes no engagement request through the marketplace names none.
    engagements: &'static [&'static str],
    /// Whether this seller publishes PROMOTIONAL MEDIA for its records.
    ///
    /// `PromotionalMedia` is "[e]mbedded promotional media provided by the creator of the
    /// product" (`smithy_query(query="shape",shape="PromotionalMedia")`), so whether a record
    /// carries any is decided by its creator — some sellers publish an image of their product
    /// and some publish none, and `promotionalMedia` is then the empty list rather than an
    /// image this catalog made up for a record whose creator provided none.
    promotional_media: bool,
    /// The compliance documents this seller publishes, which every offer whose seller of
    /// record it is reports ([`seller_compliance_documents`]). A seller that publishes none
    /// names none, and its offers then carry no `sellerComplianceDocuments` member at all.
    compliance_documents: &'static [ComplianceDocumentSeed],
}

/// What each seller of this catalog publishes.
///
/// Every seller the catalog seeds has an entry: what a record carries is read off the seller
/// that published it, so a seller added to the catalog states what it publishes here rather
/// than inheriting another seller's channels.
const SELLER_PUBLISHING: &[SellerPublishing] = &[
    SellerPublishing {
        seller_profile_id: "sp-acme",
        resources: PORTAL_AND_MAILBOX,
        engagements: &["REQUEST_FOR_PRIVATE_OFFER", "REQUEST_FOR_DEMO"],
        promotional_media: true,
        compliance_documents: &[],
    },
    SellerPublishing {
        seller_profile_id: "sp-nimbus",
        resources: MAILBOX_AND_LINE,
        engagements: &["REQUEST_FOR_DEMO"],
        promotional_media: false,
        compliance_documents: &[],
    },
    // A seller that files the certificate of its tax residency and nothing else, so an offer
    // of its own reports a country list of one document.
    SellerPublishing {
        seller_profile_id: "sp-orion",
        resources: LINE_AND_HOURS,
        engagements: &["REQUEST_FOR_PRIVATE_OFFER", "EXPRESS_PRIVATE_OFFER"],
        promotional_media: false,
        compliance_documents: TAX_RESIDENCY_ONLY,
    },
    SellerPublishing {
        seller_profile_id: "sp-zephyr",
        resources: MAILBOX_AND_LINE,
        engagements: &["REQUEST_FOR_PRIVATE_OFFER", "REQUEST_FOR_DEMO"],
        promotional_media: true,
        compliance_documents: &[],
    },
    // A seller that publishes its documentation and takes no engagement request at all, so a
    // record of its own carries one resource and an empty engagement list.
    SellerPublishing {
        seller_profile_id: "sp-helios",
        resources: DOCUMENTATION_ONLY,
        engagements: &[],
        promotional_media: false,
        compliance_documents: &[],
    },
    // A seller established in India, which publishes every compliance document that regime
    // requires: the offers it is the seller of record of report all three.
    SellerPublishing {
        seller_profile_id: "sp-vertex",
        resources: SUPPORT_PORTAL,
        engagements: &["REQUEST_FOR_DEMO"],
        promotional_media: false,
        compliance_documents: INDIAN_TAX_DOCUMENTS,
    },
    SellerPublishing {
        seller_profile_id: "sp-aurora",
        resources: MAILBOX_AND_LINE,
        engagements: &["REQUEST_FOR_PRIVATE_OFFER", "REQUEST_FOR_DEMO"],
        promotional_media: true,
        compliance_documents: &[],
    },
    // A second seller that takes no engagement request, publishing support through its portal
    // and no promotional media of its own.
    SellerPublishing {
        seller_profile_id: "sp-borealis",
        resources: SUPPORT_PORTAL,
        engagements: &[],
        promotional_media: false,
        compliance_documents: &[],
    },
    SellerPublishing {
        seller_profile_id: "sp-cirrus",
        resources: SUPPORT_CHANNELS_ONLY,
        engagements: &["REQUEST_FOR_DEMO", "EXPRESS_PRIVATE_OFFER"],
        promotional_media: true,
        compliance_documents: &[],
    },
    // A second seller established in India, so the documents an offer reports follow its own
    // seller of record rather than one seller of the catalog.
    SellerPublishing {
        seller_profile_id: "sp-delta-labs",
        resources: LINE_AND_HOURS,
        engagements: &["REQUEST_FOR_PRIVATE_OFFER"],
        promotional_media: true,
        compliance_documents: INDIAN_TAX_DOCUMENTS,
    },
    SellerPublishing {
        seller_profile_id: "sp-equinox",
        resources: DOCUMENTATION_ONLY,
        engagements: &[],
        promotional_media: false,
        compliance_documents: &[],
    },
];

/// What a seller the table above does not name publishes: NOTHING.
///
/// A record is never given another seller's channels — that substitution is what this module
/// exists to prevent — and no request can reach this entry, because what a record publishes is
/// read off the catalog's own tables rather than off anything a caller sends. The suite below
/// asserts every seller the catalog seeds is named above, so a seller added without stating
/// what it publishes is caught there rather than by a failure on a request path.
const PUBLISHES_NOTHING: SellerPublishing = SellerPublishing {
    seller_profile_id: "",
    resources: &[],
    engagements: &[],
    promotional_media: false,
    compliance_documents: &[],
};

/// What the seller `seller_profile_id` publishes, per [`SELLER_PUBLISHING`].
fn publishing(seller_profile_id: &str) -> &'static SellerPublishing {
    SELLER_PUBLISHING
        .iter()
        .find(|published| published.seller_profile_id == seller_profile_id)
        .unwrap_or(&PUBLISHES_NOTHING)
}

/// The page a seller publishes for one kind of engagement: the form or page a buyer is sent
/// to, which `SellerEngagement$value` ("[t]he engagement value, such as a URL to the engagement
/// form") carries and this emulator serves itself.
///
/// `None` for a `SellerEngagementType` this catalog serves no page for: an engagement is a page
/// a buyer follows, so one with no page to follow is not published at all rather than published
/// at another engagement's address. The suite below asserts every engagement the table above
/// names has a page of its own.
fn engagement_page(engagement_type: &str) -> Option<CatalogPageKind> {
    match engagement_type {
        "REQUEST_FOR_PRIVATE_OFFER" => Some(CatalogPageKind::PrivateOfferRequest),
        "REQUEST_FOR_DEMO" => Some(CatalogPageKind::DemoRequest),
        "EXPRESS_PRIVATE_OFFER" => Some(CatalogPageKind::ExpressPrivateOffer),
        _ => None,
    }
}

/// Whether the seller `seller_profile_id` publishes promotional media for its records, per
/// [`SellerPublishing::promotional_media`]: a record whose creator publishes none carries no
/// promotional media at all.
pub(crate) fn publishes_promotional_media(seller_profile_id: &str) -> bool {
    publishing(seller_profile_id).promotional_media
}

/// The resources the record `record` carries: the ones its seller publishes, each with the
/// `resourceType` it is and the `contentType` its content is in.
///
/// `contacts` are this record's own support channels, so two records of one seller report that
/// seller's channels at their own mailbox and line.
pub(crate) fn seller_resources(
    seller_profile_id: &str,
    contacts: &SellerContacts<'_>,
    record: &str,
) -> Vec<Resource> {
    publishing(seller_profile_id)
        .resources
        .iter()
        .map(|seed| Resource {
            resource_type: seed.resource_type.to_string(),
            content_type: seed.content.content_type().to_string(),
            value: seed.content.stored(contacts, record),
            display_name: Some(seed.display_name.to_string()),
        })
        .collect()
}

/// The engagements the record `record` offers a buyer: the ones its seller publishes, each
/// stored as the path of the page this emulator serves that engagement at. A seller that
/// publishes none gives the record the empty list.
pub(crate) fn seller_engagements(seller_profile_id: &str, record: &str) -> Vec<SellerEngagement> {
    publishing(seller_profile_id)
        .engagements
        .iter()
        .filter_map(|engagement_type| {
            Some(SellerEngagement {
                engagement_type: (*engagement_type).to_string(),
                // `SellerEngagementContentType` declares one value, `LINK`
                // (`smithy_query(query="shape",shape="SellerEngagementContentType")`), so every
                // engagement is a page a buyer follows.
                content_type: "LINK".to_string(),
                value: catalog_page_path(engagement_page(engagement_type)?, record),
            })
        })
        .collect()
}

/// The compliance documents the seller `seller_profile_id` publishes, keyed by the
/// `CountryCode` whose regime requires them, in document-type order within each country.
///
/// Each document is stored as the PATH of the page this emulator serves it at
/// ([`catalog_pages`]), because `contentType` `LINK` is an address a client DEREFERENCES: the
/// authority is stamped on by the read that reports it
/// ([`announced_compliance_documents`]). The subject of the page is the seller and the
/// document type, so one document of one seller is one address however many offers report it.
///
/// EMPTY for a seller that publishes none, which is what makes the optional map absent on
/// that seller's offers rather than an empty object.
pub(crate) fn seller_compliance_documents(
    seller_profile_id: &str,
) -> BTreeMap<String, Vec<SellerComplianceDocument>> {
    let mut documents: BTreeMap<String, Vec<SellerComplianceDocument>> = BTreeMap::new();
    for seed in publishing(seller_profile_id).compliance_documents {
        documents
            .entry(seed.country_code.to_string())
            .or_default()
            .push(SellerComplianceDocument {
                // `ResourceContentType` `LINK` is the format of a value a client follows,
                // which is what a document published as a page is.
                content_type: "LINK".to_string(),
                value: catalog_page_path(
                    CatalogPageKind::ComplianceDocument,
                    &format!("{seller_profile_id}/{}", seed.document_type),
                ),
                display_name: Some(seed.display_name.to_string()),
                document_type: seed.document_type.to_string(),
            });
    }
    documents
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The contacts of one record, as the seeder holds them.
    fn contacts() -> SellerContacts<'static> {
        SellerContacts {
            support_email: "support@example.com",
            support_phone: "+1-206-555-0101",
        }
    }

    /// RULE: a record reports the resources its own seller publishes, each with the
    /// `resourceType` the stored resource is and the `contentType` its stored content is in —
    /// so what the two required enums report differs from seller to seller.
    #[test]
    fn a_records_resources_are_the_ones_its_seller_publishes() {
        let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
        let mut sizes: BTreeSet<usize> = BTreeSet::new();
        for published in SELLER_PUBLISHING {
            let seller = published.seller_profile_id;
            let resources = seller_resources(seller, &contacts(), "l-0001-analytics");
            sizes.insert(resources.len());
            for resource in &resources {
                let case = format!("{seller} {}", resource.display_name.as_deref().unwrap_or(""));
                let expected_format = match resource.value.as_str() {
                    value if value.contains('@') && !value.contains(' ') => "EMAIL",
                    value if value.starts_with('+') => "PHONE_NUMBER",
                    value if value.starts_with('/') => "LINK",
                    _ => "OTHER",
                };
                assert_eq!(
                    resource.content_type, expected_format,
                    "case {case}: the contentType must be the format of the stored value, got \
                     {resource:?}"
                );
                pairs.insert((
                    resource.resource_type.clone(),
                    resource.content_type.clone(),
                ));
            }
        }
        for pair in [
            ("MANUFACTURER_SUPPORT", "EMAIL"),
            ("MANUFACTURER_SUPPORT", "PHONE_NUMBER"),
            ("MANUFACTURER_SUPPORT", "LINK"),
            ("MANUFACTURER_SUPPORT", "OTHER"),
            ("MANUFACTURER_INSTRUCTIONS", "LINK"),
            ("MANUFACTURER_INSTRUCTIONS", "OTHER"),
        ] {
            assert!(
                pairs.contains(&(pair.0.to_string(), pair.1.to_string())),
                "case {pair:?}: the catalog's sellers must publish a resource of that kind in \
                 that format, got {pairs:?}"
            );
        }
        assert!(
            sizes.len() > 1,
            "case setup: sellers must publish resource sets of differing length, got {sizes:?}"
        );
    }

    /// RULE: a record offers the engagements its own seller publishes, each at the page this
    /// emulator serves for THAT record — and the empty list for a seller that publishes none.
    #[test]
    fn a_records_engagements_are_the_ones_its_seller_publishes() {
        let mut offering = 0_usize;
        let mut silent = 0_usize;
        for published in SELLER_PUBLISHING {
            let seller = published.seller_profile_id;
            let engagements = seller_engagements(seller, "p-0001-analytics-core");
            let kinds: BTreeSet<String> = engagements
                .iter()
                .map(|engagement| engagement.engagement_type.clone())
                .collect();
            assert_eq!(
                kinds.len(),
                engagements.len(),
                "case {seller}: no engagement kind is offered twice, got {engagements:?}"
            );
            let addresses: BTreeSet<String> = engagements
                .iter()
                .map(|engagement| engagement.value.clone())
                .collect();
            assert_eq!(
                addresses.len(),
                engagements.len(),
                "case {seller}: each engagement names a page of its own, got {engagements:?}"
            );
            for engagement in &engagements {
                assert_eq!(
                    engagement.content_type, "LINK",
                    "case {seller}: an engagement is a page a buyer follows, got {engagement:?}"
                );
                assert!(
                    catalog_page_route(&engagement.value).is_some(),
                    "case {seller}: the stored engagement value must read back as a page of \
                     this emulator, got {engagement:?}"
                );
            }
            match engagements.is_empty() {
                true => silent += 1,
                false => offering += 1,
            }
        }
        assert!(
            offering > 0 && silent > 0,
            "case setup: the catalog must hold sellers that offer engagements and sellers that \
             offer none, got {offering} offering and {silent} silent"
        );
    }

    /// RULE: every seller the seeded catalog publishes records for states what it publishes
    /// here, and every engagement a seller offers has a page of its own — so no record is ever
    /// answered from another seller's channels, and none announces an engagement with no page
    /// behind it.
    ///
    /// Rows: every seller named by a stored listing or product of the catalog, and every
    /// engagement kind the table names.
    #[test]
    fn every_seller_and_engagement_the_catalog_seeds_is_stated_here() {
        let state = ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::default();
        let mut sellers: BTreeSet<String> = BTreeSet::new();
        for listing in state.listings.values() {
            sellers.insert(listing.publisher.seller_profile_id.clone());
        }
        for product in state.products.values() {
            sellers.insert(product.manufacturer.seller_profile_id.clone());
        }
        assert!(
            sellers.len() > 5,
            "case setup: the catalog must publish records of several sellers, got {sellers:?}"
        );
        let named: BTreeSet<String> = SELLER_PUBLISHING
            .iter()
            .map(|published| published.seller_profile_id.to_string())
            .collect();
        for seller in &sellers {
            assert!(
                named.contains(seller),
                "case {seller}: every seller of the catalog must state what it publishes, got \
                 {named:?}"
            );
        }
        for published in SELLER_PUBLISHING {
            for engagement_type in published.engagements {
                assert!(
                    engagement_page(engagement_type).is_some(),
                    "case {} {engagement_type}: an engagement a seller offers must have a page \
                     a buyer engages at",
                    published.seller_profile_id
                );
            }
        }
    }
}
