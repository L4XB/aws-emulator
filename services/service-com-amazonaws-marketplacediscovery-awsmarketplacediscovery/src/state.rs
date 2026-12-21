// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-marketplacediscovery-awsmarketplacediscovery service.
//!
//! AWS Marketplace Discovery is a READ-ONLY API: every operation is `@readonly` and the
//! model declares no create/put operation, so a client has no way to put data into the
//! catalog it reads. The emulator therefore owns a seeded catalog here, built once on
//! [`Default`], and every handler computes its response by looking the requested id up in
//! it. Nothing in this module mutates after seeding.
//!
//! Besides the catalog this module owns the three things more than one operation needs:
//!
//! * locale resolution ([`resolve_requested_locale`], [`Localized`]), per the `Locale`
//!   shape's documentation;
//! * the opaque pagination cursor the `@paginated` operations share
//!   ([`page_cursor`]: [`encode_page_token`], [`decode_page_token`], [`page`]);
//! * the projections from stored records onto wire shapes
//!   ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::listing_summary`],
//!   [`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::purchase_options`]);
//! * the addresses a record publishes for a client to FETCH — its logo thumbnail image
//!   ([`listing_logo`]), beside
//!   the buyer-facing pages of a SaaS fulfillment option ([`saas_fulfillment`]) and the
//!   documents and images a record publishes elsewhere ([`catalog_pages`]) — each announced on
//!   the address this process answers requests at ([`announced_page_base`]) and served by
//!   `crate::service`;
//! * the listing match set `SearchListings` pages over and `SearchFacets` counts facets
//!   from ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::search_matches`],
//!   [`matches_every_search_filter`]);
//! * the attributes of a listing beyond its own record — the case studies, specializations
//!   and trust center records `ListListingAttributes` pages over, which the two summaries a
//!   search result carries and four of the facets restate ([`listing_attributes`]);
//! * the purchase conditions a listing or product reports, derived from the offers it is
//!   sold through ([`purchase_indicators`]);
//! * the member-`@pattern` check the framework's input walk cannot make for an
//!   unanchored expression ([`validate_search_text`]).

use std::collections::BTreeMap;

/// The per-category tier of the seeded catalog, which is what makes a search over the whole
/// catalog and a facet-refined one alike continuable.
mod taxonomy_rows;

/// The key features each record of that tier offers its customers, stated per subject — the
/// subcategory the record is classified at — so every record states its own.
mod taxonomy_features;

/// Where this emulator serves the buyer-facing pages a SaaS fulfillment option's record
/// names, and the addresses it announces them at.
mod saas_fulfillment;

/// Where this emulator serves the documents and images a catalog record publishes beside its
/// logo, and the addresses it announces them at.
mod catalog_pages;

/// The scheme and authority every address this service publishes for a client to FETCH is
/// announced on: the one this process answers requests at.
mod announced_address;

/// The media record a catalog record's logo thumbnail is held as, the address this emulator
/// announces it at, and the image it serves there.
mod listing_logo;

/// What a listing's review sources report about it: the rating and the count each of them
/// states over the reviews IT holds.
mod listing_reviews;

/// The sealed continuation token every `@paginated` read of this service hands out, and
/// the key this store seals one under.
mod page_cursor;

/// The authenticator every address this service publishes for a client to FETCH carries, so
/// that a path a caller assembled resolves to nothing.
mod media_address;

/// The keyword terms, filter refusals and per-listing predicate both search operations of
/// this service share.
mod search_filters;

/// The listing attributes `ListListingAttributes` pages over — the case studies,
/// specializations and trust center records of one listing — and the summaries of them a
/// search result carries.
mod listing_attributes;

/// The purchase conditions a listing or product reports, derived from the purchase options
/// it is sold through.
mod purchase_indicators;

/// What the seller of a catalog record publishes beside it: the support and instruction
/// resources the record carries, and the engagements it offers a buyer.
mod seller_publishing;

/// The identifier this catalog issues for one fulfillment option of a product, which carries
/// nothing of the product it fulfils or the route it delivers.
mod fulfillment_option_identity;
mod breadth_rows;
pub(crate) use breadth_rows::*;

/// What an API fulfillment option publishes beyond its type, and the payment protocols a
/// listing supports because of it.
mod api_fulfillment;
pub use api_fulfillment::{api_option, payment_protocol, ApiAccess};

/// The principal offers this catalog holds, the third kind of purchase option.
mod principal_offers;
pub use principal_offers::{announced_principal_offer_terms, PrincipalOffer};

/// The one projection of an offer and of a product, shared by the single and batch reads.
mod batch_results;
pub use batch_results::{batch_get_not_found, reject_repeated_batch_identifiers};

pub(crate) use fulfillment_option_identity::issued_fulfillment_option_id;

pub(crate) use seller_publishing::{
    publishes_promotional_media, seller_compliance_documents, seller_engagements, seller_resources,
    SellerContacts,
};

pub use listing_attributes::{ListingAttributes, HAS_TRUST_CENTER};
pub use search_filters::*;

pub use page_cursor::{decode_page_token, encode_page_token, page, PageCursorKey};

pub use announced_address::announced_page_base;

pub use catalog_pages::{
    announced_compliance_documents, announced_engagements, announced_offer_terms, announced_page,
    announced_promotional_media, announced_resources, catalog_page_not_found_page,
    catalog_page_path, catalog_page_route, CatalogPageAddress, CatalogPageKind, PublishedPage,
    ServedCatalogPage, CATALOG_PAGE_IMAGE_MEDIA_TYPE, CATALOG_PAGE_MEDIA_TYPE,
};

pub use saas_fulfillment::{
    saas_page_not_found_page, saas_page_path, saas_page_route, saas_page_url,
    SaasPage, SaasServedPages, SAAS_FULFILLMENT_PLANE_SEGMENT, SAAS_PAGE_MEDIA_TYPE,
};

pub use listing_logo::{
    logo_path, logo_route, logo_url, LogoMedia, LISTING_MEDIA_PLANE_SEGMENT, LOGO_MEDIA_TYPE,
};

pub use listing_reviews::{review_source_name, REVIEW_SOURCE, REVIEW_SOURCES};

use crate::ops::types::{
    AmazonMachineImageEbsVolume, AmazonMachineImageFulfillmentOption,
    AmazonMachineImageOperatingSystem, AmazonMachineImageRecommendation,
    AmazonMachineImageSecurityGroup, ApiAccessConfiguration, ApiAgenticCommerceConfiguration,
    ApiEndpoint, ApiFulfillmentOption, ApiIntegrationProtocol, ApiKmsKeySource,
    ApiPublicKeySource, ApiRegistrationWithSellerConfiguration, AwsSupportedService,
    AwsVpcSseConnectFulfillmentOption, BatchGetError, Category, CloudFormationFulfillmentOption,
    ContainerFulfillmentOption, ContainerOperatingSystem, DataArtifact,
    DataAsAServiceFulfillmentOption, DataExchangeFulfillmentOption, DimensionDiscount,
    DiscountAppliesTo, DiscountPricingTerm, DiscountProduct, DiscountRule, DocumentItem,
    Ec2ImageBuilderComponentFulfillmentOption, EcrPublicFulfillmentOption,
    EksAddOnFulfillmentOption,
    EksAddOnOperatingSystem, FreeTrialPricingTerm, FulfillmentOption, FulfillmentOptionSummary,
    GetOfferResult, GetProductResult,
    GrantItem, HelmFulfillmentOption, RenewalTerm,
    HelmOperatingSystem, LegalTerm, ListingBadge, ListingSummary,
    ListingSummaryAssociatedEntity, OfferAssociatedEntity, OfferInformation, OfferSetInformation,
    OfferTerm, PaymentProtocol, PricingModel,
    PricingUnit, PrincipalOfferTerm, ProductInformation, ProfessionalServicesFulfillmentOption,
    PurchaseOptionAssociatedEntity, PurchaseOptionBadge,
    PromotionalEmbeddedImage, PromotionalEmbeddedVideo, PromotionalMedia, PurchaseOptionSummary,
    RateCardItem, RecurringPaymentTerm, Resource, ReviewSourceSummary,
    ReviewSummary, RtbModuleFulfillmentOption, SaasFulfillmentOption,
    SageMakerAlgorithmFulfillmentOption,
    SageMakerAlgorithmRecommendation, SageMakerModelFulfillmentOption,
    SageMakerModelRecommendation, SearchFilter, SellerComplianceDocument, SellerEngagement,
    SellerInformation, SupportTerm,
    UsageBasedPricingTerm, UsageBasedRateCardItem, UseCase, UseCaseEntry, UseCaseInformation,
    UseCaseSummary, UseCaseSummaryEntry, ValidityTerm,
};

/// The locale the service returns content in when none is requested, and the fallback for
/// a supported locale the catalog has no translation for.
///
/// Source: the `Locale` shape's documentation —
/// `smithy_query(query="doc",shape="Locale")`: "If omitted or null, the service returns
/// content in the default locale (`en-US`)".
pub const DEFAULT_LOCALE: &str = "en-US";

/// The locales this service supports.
///
/// Source: the `Locale` shape's documentation —
/// `smithy_query(query="doc",shape="Locale")`: `en-US` (service default, also resolves
/// from `en`), `fr`, `es`, `ko`, `ja`.
pub const SUPPORTED_LOCALES: &[&str] = &[DEFAULT_LOCALE, "fr", "es", "ko", "ja"];

/// The `VISIBILITY_SCOPE` value `ListPurchaseOptions` accepts.
///
/// Source: `PurchaseOptionFilter$filterValues` documentation — "`VISIBILITY_SCOPE` – The
/// visibility scope to filter by: `PRIVATE`".
pub const VISIBILITY_SCOPE_FILTER_VALUES: &[&str] = &["PRIVATE"];

/// The `AVAILABILITY_STATUS` values `ListPurchaseOptions` accepts.
///
/// Source: `PurchaseOptionFilter$filterValues` documentation — "`AVAILABILITY_STATUS` –
/// One or more availability statuses to filter by: `AVAILABLE` or `EXPIRED`".
pub const AVAILABILITY_STATUS_VALUES: &[&str] =
    &[AVAILABILITY_STATUS_AVAILABLE, AVAILABILITY_STATUS_EXPIRED];

/// The `AVAILABILITY_STATUS` of a purchase option still on sale
/// ([`availability_status`]).
pub const AVAILABILITY_STATUS_AVAILABLE: &str = "AVAILABLE";

/// The `AVAILABILITY_STATUS` of a purchase option whose expiration instant has passed.
pub const AVAILABILITY_STATUS_EXPIRED: &str = "EXPIRED";

/// The visibility scope of a purchase option that only invited buyers see.
pub const VISIBILITY_PRIVATE: &str = "PRIVATE";
/// The visibility scope of a purchase option every buyer sees.
pub const VISIBILITY_PUBLIC: &str = "PUBLIC";

/// Seconds in a day, for the seeded catalog's relative timestamps.
const DAY: i64 = 24 * 60 * 60;

/// The human-readable name of every listing badge, which is what `ListingBadge$displayName`
/// carries.
///
/// Source: the `ListingBadgeType` enum
/// (`smithy_query(query="shape",shape="ListingBadgeType")`), generated as
/// `LISTING_BADGE_TYPE_VALUES`. The order is the order a listing reports its badges in, so
/// two listings never disagree about where a badge appears.
pub const LISTING_BADGE_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("AWS_FREE_TIER", "AWS Free Tier"),
    ("DEPLOYED_ON_AWS", "Deployed on AWS"),
    ("FREE_TRIAL", "Free trial"),
    ("MULTI_PRODUCT", "Multiple products"),
    ("QUICK_LAUNCH", "Quick Launch"),
];

/// The human-readable name of every purchase-option badge, which is what
/// `PurchaseOptionBadge$displayName` carries.
///
/// Source: the `PurchaseOptionBadgeType` enum
/// (`smithy_query(query="shape",shape="PurchaseOptionBadgeType")`), generated as
/// `PURCHASE_OPTION_BADGE_TYPE_VALUES`; the names are AWS's label for each value
/// (`AUTO_RENEW` is rendered hyphenated, "Auto-renew"). The order is the enum's, so two
/// purchase options never disagree about where a badge appears, exactly as
/// [`LISTING_BADGE_DISPLAY_NAMES`] does for a listing.
pub const PURCHASE_OPTION_BADGE_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("PRIVATE_PRICING", "Private pricing"),
    ("FUTURE_DATED", "Future dated"),
    ("REPLACEMENT_OFFER", "Replacement offer"),
    ("AUTO_RENEW", "Auto-renew"),
    ("AMENDMENT", "Amendment"),
];

/// The human-readable name of every fulfillment option type, which is what both
/// `FulfillmentOptionSummary$displayName` ("The human-readable name of the fulfillment
/// option type") and each fulfillment option's `fulfillmentOptionDisplayName` ("A
/// human-readable name for the fulfillment option type") carry — so one table serves both
/// and a product's detail can never disagree with its summary on a type's name.
///
/// Source: the `FulfillmentOptionType` enum's values
/// (`smithy_query(query="shape",shape="FulfillmentOptionType")`) paired with the
/// `FulfillmentOption` union member documentation that names each one.
pub const FULFILLMENT_OPTION_TYPE_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("AMAZON_MACHINE_IMAGE", "Amazon Machine Image"),
    ("API", "API"),
    ("CLOUDFORMATION_TEMPLATE", "AWS CloudFormation template"),
    ("CONTAINER", "Container"),
    ("HELM", "Helm chart"),
    ("EKS_ADD_ON", "Amazon EKS add-on"),
    ("EC2_IMAGE_BUILDER_COMPONENT", "EC2 Image Builder component"),
    ("DATA_EXCHANGE", "AWS Data Exchange"),
    ("PROFESSIONAL_SERVICES", "Professional services"),
    ("SAAS", "SaaS"),
    ("SAGEMAKER_ALGORITHM", "SageMaker algorithm"),
    ("SAGEMAKER_MODEL", "SageMaker model"),
    ("RTB_MODULE", "AWS RTB Fabric module"),
    ("ECR_PUBLIC", "Amazon ECR Public"),
    ("DATA_AS_A_SERVICE", "Data as a Service"),
    ("AWS_VPC_SSE_CONNECT", "AWS VPC SSE Connect"),
];

/// The `DeployedOnAwsStatus` each `FulfillmentOptionType` implies for the product it
/// fulfills.
///
/// Source: `GetProductOutput$deployedOnAws` — "Indicates whether the product is deployed on
/// AWS infrastructure" (`smithy_query(query="shape",shape="GetProductOutput")`) — read
/// against what each `FulfillmentOption` union member delivers:
///
/// * `DEPLOYED` — the option delivers an artifact that RUNS on AWS infrastructure once
///   fulfilled: a machine image, a CloudFormation stack, a container, a Helm chart, an EKS
///   add-on, an Image Builder component, a SageMaker algorithm or model package.
/// * `NOT_DEPLOYED` — the option delivers software the buyer only ACCESSES, hosted by the
///   seller and deployed on no AWS infrastructure of the buyer's: a SaaS subscription or an
///   API.
/// * `NOT_APPLICABLE` — the option delivers no deployable software at all, so deployment
///   does not apply: a Data Exchange data set, data the seller delivers as a service, or a
///   professional services engagement.
///
/// The table is keyed by the model's own enum values
/// (`smithy_query(query="shape",shape="FulfillmentOptionType")`), so a product's reported
/// status cannot disagree with the fulfillment it reports.
pub const FULFILLMENT_DEPLOYMENT_STATUS: &[(&str, &str)] = &[
    ("AMAZON_MACHINE_IMAGE", "DEPLOYED"),
    ("API", "NOT_DEPLOYED"),
    ("CLOUDFORMATION_TEMPLATE", "DEPLOYED"),
    ("CONTAINER", "DEPLOYED"),
    ("HELM", "DEPLOYED"),
    ("EKS_ADD_ON", "DEPLOYED"),
    ("EC2_IMAGE_BUILDER_COMPONENT", "DEPLOYED"),
    ("DATA_EXCHANGE", "NOT_APPLICABLE"),
    ("PROFESSIONAL_SERVICES", "NOT_APPLICABLE"),
    ("SAAS", "NOT_DEPLOYED"),
    ("SAGEMAKER_ALGORITHM", "DEPLOYED"),
    ("SAGEMAKER_MODEL", "DEPLOYED"),
    // A module the buyer attaches to its own AWS RTB Fabric links, so the seller's software
    // runs on AWS infrastructure once fulfilled.
    ("RTB_MODULE", "DEPLOYED"),
    // A container image the buyer pulls from Amazon ECR Public and runs itself, exactly as
    // the `CONTAINER` route is.
    ("ECR_PUBLIC", "DEPLOYED"),
    // Data the seller delivers as a service: no deployable software at all.
    ("DATA_AS_A_SERVICE", "NOT_APPLICABLE"),
    // A service the seller hosts and the buyer reaches from its own VPC, so nothing of it is
    // deployed on the buyer's AWS infrastructure.
    ("AWS_VPC_SSE_CONNECT", "NOT_DEPLOYED"),
];

/// The deployment status one fulfillment option type implies, per
/// [`FULFILLMENT_DEPLOYMENT_STATUS`].
///
/// A `FulfillmentOptionType` the model gains later is not classed yet, and a fulfillment
/// nothing is known about supports no claim that the product runs on AWS — so it reports
/// `NOT_APPLICABLE` rather than guessing a deployment.
pub fn deployment_status(option_type: &str) -> &'static str {
    FULFILLMENT_DEPLOYMENT_STATUS
        .iter()
        .find(|(fulfillment, _)| *fulfillment == option_type)
        .map_or("NOT_APPLICABLE", |(_, status)| *status)
}

/// The human-readable name of one fulfillment option type, or the type itself when the
/// model grows a value this table does not name yet.
pub fn fulfillment_option_display_name(option_type: &str) -> String {
    FULFILLMENT_OPTION_TYPE_DISPLAY_NAMES
        .iter()
        .find(|(value, _)| *value == option_type)
        .map_or_else(|| option_type.to_string(), |(_, name)| (*name).to_string())
}

/// The `fulfillmentOptionId` of a fulfillment option, whichever member of the
/// `FulfillmentOption` union it is: every member of the union declares the member.
pub fn fulfillment_option_id(option: &FulfillmentOption) -> &str {
    match option {
        FulfillmentOption::amazonMachineImageFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::apiFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::cloudFormationFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::containerFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::helmFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::eksAddOnFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::ec2ImageBuilderComponentFulfillmentOption(o) => {
            &o.fulfillment_option_id
        }
        FulfillmentOption::dataExchangeFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::professionalServicesFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::saasFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::sageMakerAlgorithmFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::sageMakerModelFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::rtbModuleFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::ecrPublicFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::dataAsAServiceFulfillmentOption(o) => &o.fulfillment_option_id,
        FulfillmentOption::awsVpcSseConnectFulfillmentOption(o) => &o.fulfillment_option_id,
    }
}

/// The `fulfillmentOptionType` of a fulfillment option, whichever member of the
/// `FulfillmentOption` union it is.
pub fn fulfillment_option_type(option: &FulfillmentOption) -> &str {
    match option {
        FulfillmentOption::amazonMachineImageFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::apiFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::cloudFormationFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::containerFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::helmFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::eksAddOnFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::ec2ImageBuilderComponentFulfillmentOption(o) => {
            &o.fulfillment_option_type
        }
        FulfillmentOption::dataExchangeFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::professionalServicesFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::saasFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::sageMakerAlgorithmFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::sageMakerModelFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::rtbModuleFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::ecrPublicFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::dataAsAServiceFulfillmentOption(o) => &o.fulfillment_option_type,
        FulfillmentOption::awsVpcSseConnectFulfillmentOption(o) => &o.fulfillment_option_type,
    }
}

/// Replace a fulfillment option's `usageInstructions` — the buyer-facing text every
/// member of the union that has any carries. Answers `false` for the two members the
/// model gives no instructions (`DataExchangeFulfillmentOption`,
/// `ProfessionalServicesFulfillmentOption`), which have nothing to translate.
fn set_usage_instructions(option: &mut FulfillmentOption, instructions: String) -> bool {
    let instructions = Some(instructions);
    match option {
        FulfillmentOption::amazonMachineImageFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::apiFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::cloudFormationFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::containerFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::helmFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::eksAddOnFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::ec2ImageBuilderComponentFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::saasFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::sageMakerAlgorithmFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::sageMakerModelFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::rtbModuleFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::ecrPublicFulfillmentOption(o) => o.usage_instructions = instructions,
        FulfillmentOption::dataAsAServiceFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::awsVpcSseConnectFulfillmentOption(o) => {
            o.usage_instructions = instructions;
        }
        FulfillmentOption::dataExchangeFulfillmentOption(_)
        | FulfillmentOption::professionalServicesFulfillmentOption(_) => return false,
    }
    true
}

/// A fulfillment option of a product, as the catalog stores it: the option in the default
/// locale plus whatever translations of its buyer-facing text the catalog holds.
///
/// A translation is derived FROM the default-locale option, so it can never disagree with
/// it on the option's identity, type or deployment detail.
#[derive(Debug, Clone)]
pub struct FulfillmentOptionRecord {
    default: FulfillmentOption,
    translations: BTreeMap<String, FulfillmentOption>,
    /// The buyer-facing pages this record names, which this emulator serves itself and
    /// announces at its own endpoint ([`Self::announced`]). A record names none unless it
    /// says so, so no address is published for an option the catalog holds no page for.
    served_pages: SaasServedPages,
}

impl FulfillmentOptionRecord {
    /// Store `option` as this product's fulfillment option in the default locale.
    pub fn new(option: FulfillmentOption) -> Self {
        Self {
            default: option,
            translations: BTreeMap::new(),
            served_pages: SaasServedPages::default(),
        }
    }

    /// Record that this option's record names `pages`, the buyer-facing pages of it this
    /// emulator serves.
    #[must_use]
    fn serving(mut self, pages: SaasServedPages) -> Self {
        self.served_pages = pages;
        self
    }

    /// Record `locale`'s translation of this option's usage instructions.
    ///
    /// PANICS in a debug build when this option's union member carries no
    /// `usageInstructions`, so a translation that would silently store a copy of the
    /// default-locale option is caught where it is written.
    #[must_use]
    pub fn translate(mut self, locale: &str, usage_instructions: &str) -> Self {
        let mut translated = self.default.clone();
        let applied = set_usage_instructions(&mut translated, usage_instructions.to_string());
        debug_assert!(
            applied,
            "fulfillment option {} of type {} carries no usageInstructions to translate",
            self.id(),
            self.option_type()
        );
        self.translations.insert(locale.to_string(), translated);
        self
    }

    /// This option in `locale`, falling back to the default-locale option.
    pub fn option(&self, locale: &str) -> FulfillmentOption {
        self.translations
            .get(locale)
            .unwrap_or(&self.default)
            .clone()
    }

    /// This option in `locale` as it is ANNOUNCED on `endpoint_base`: the stored option with
    /// each buyer-facing page the record names
    /// carried as the address this emulator serves that page at
    /// ([`saas_page_url`]), and no such member at all for a record that names none.
    ///
    /// `fulfillmentUrl` and `launchUrl` are the two addresses a BUYER follows rather than
    /// calls, so they have to lead back to this emulator; every other member is the stored
    /// record's, unchanged. An API option names the same registration landing page through
    /// its `registrationWithSeller` access model, stored as that page's path, so it is
    /// announced on the same address the SaaS members are.
    pub fn announced(&self, locale: &str, endpoint_base: &str) -> FulfillmentOption {
        let mut option = self.option(locale);
        match &mut option {
            FulfillmentOption::saasFulfillmentOption(saas) => {
                let id = saas.fulfillment_option_id.clone();
                saas.fulfillment_url = self
                    .served_pages
                    .names(SaasPage::Registration)
                    .then(|| saas_page_url(endpoint_base, &id, SaasPage::Registration));
                saas.launch_url = self
                    .served_pages
                    .names(SaasPage::Launch)
                    .then(|| saas_page_url(endpoint_base, &id, SaasPage::Launch));
            }
            FulfillmentOption::apiFulfillmentOption(api) => {
                for model in &mut api.access_models {
                    if let ApiAccessConfiguration::registrationWithSeller(registration) = model {
                        registration.fulfillment_url =
                            announced_page(&registration.fulfillment_url, endpoint_base);
                    }
                }
            }
            _ => {}
        }
        option
    }

    /// The option's `fulfillmentOptionId`, which no translation changes.
    pub fn id(&self) -> &str {
        fulfillment_option_id(&self.default)
    }

    /// The option's `fulfillmentOptionType`, which no translation changes.
    pub fn option_type(&self) -> &str {
        fulfillment_option_type(&self.default)
    }

    /// Whether this option supports Quick Launch.
    ///
    /// Two arms of the `FulfillmentOption` union model it: `SaasFulfillmentOption$quickLaunch`
    /// ("Specifies whether the SaaS product supports quick-launch deployment") and
    /// `ApiFulfillmentOption$quickLaunch` ("Specifies whether the fulfillment option supports
    /// Quick Launch"). No other arm models quick launch at all, so no other arm claims it.
    pub fn supports_quick_launch(&self) -> bool {
        match &self.default {
            FulfillmentOption::saasFulfillmentOption(option) => option.quick_launch == "ENABLED",
            FulfillmentOption::apiFulfillmentOption(option) => {
                option.quick_launch.as_deref() == Some("ENABLED")
            }
            _ => false,
        }
    }

    /// The summary of this option's type, as `FulfillmentOptionSummary`.
    pub fn summary(&self) -> FulfillmentOptionSummary {
        FulfillmentOptionSummary {
            fulfillment_option_type: self.option_type().to_string(),
            display_name: fulfillment_option_display_name(self.option_type()),
        }
    }
}

/// Wall-clock seconds since the Unix epoch.
pub fn now_secs() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    )
    .unwrap_or(0)
}

/// The instant the FIRST record of this catalog became available for fulfillment:
/// `2023-11-07T00:00:00Z`, as seconds since the Unix epoch.
///
/// A stored instant rather than one read off the clock, because that is what the member it
/// feeds reports: `availableFromTime` is "[t]he date and time when the SaaS product became
/// available for fulfillment" (`smithy_query(query="shape",shape="SaasFulfillmentOption")`) — a
/// fact about the RECORD, not about when the record is read. Derived from the clock it would
/// move with every call and every boot, so a client that sorts or filters by availability, or
/// renders "available since", would report the moment of the call for every product.
const FULFILLMENT_EPOCH: i64 = 1_699_315_200;

/// The instant the records of catalog block `sequence` became available for fulfillment: the
/// catalog's own availability epoch plus one day per block, so each record block carries a
/// distinct stored instant that is the same on every boot and in the past however long the
/// process has been running.
fn available_for_fulfillment_since(sequence: usize) -> i64 {
    FULFILLMENT_EPOCH + i64::try_from(sequence).unwrap_or(0) * DAY
}

/// Translatable text of a catalog record.
#[derive(Debug, Clone, Default)]
pub struct LocalizedText {
    pub name: String,
    pub short_description: String,
    pub long_description: String,
}

/// A record's text in the default locale plus whatever translations the catalog holds.
///
/// Holding the default-locale text outside the translation map makes "there is always
/// content in the default locale" a property of the type rather than of the seed.
#[derive(Debug, Clone, Default)]
pub struct Localized {
    pub default: LocalizedText,
    pub translations: BTreeMap<String, LocalizedText>,
}

impl Localized {
    /// The locale the content of this record is actually returned in.
    ///
    /// Per the `Locale` documentation: the preferred locale when translated content for it
    /// exists, and the default locale when it does not.
    pub fn content_locale(&self, preferred: &'static str) -> &'static str {
        if preferred == DEFAULT_LOCALE || self.translations.contains_key(preferred) {
            preferred
        } else {
            DEFAULT_LOCALE
        }
    }

    /// The text for `locale`, falling back to the default-locale text.
    pub fn text(&self, locale: &str) -> &LocalizedText {
        self.translations.get(locale).unwrap_or(&self.default)
    }
}

/// A listing in the seeded catalog.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub listing_id: String,
    pub text: Localized,
    /// The media record the catalog holds for this listing's logo thumbnail. The ADDRESS it
    /// is announced at is composed per read, from the address this process answers requests
    /// at ([`LogoMedia::announced`]), because that is where the image is served.
    pub logo: LogoMedia,
    pub integration_guide: Option<String>,
    pub categories: Vec<Category>,
    pub highlights: Vec<String>,
    /// Products this listing is associated with; every one of them points back here
    /// through [`Product::listing_id`]. A listing's fulfillment option summaries are
    /// derived from these products' fulfillment options
    /// ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::listing_fulfillment_option_summaries`]).
    pub product_ids: Vec<String>,
    /// Offers this listing is associated with. A listing's pricing models and pricing units
    /// are derived from these offers
    /// ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::listing_pricing_models`]).
    pub offer_ids: Vec<String>,
    pub publisher: SellerInformation,
    pub promotional_media: Vec<PromotionalMedia>,
    pub resources: Vec<Resource>,
    pub seller_engagements: Vec<SellerEngagement>,
    pub use_cases: Vec<UseCaseEntry>,
    /// What this listing's review sources report about it, and `None` for a listing no source
    /// reports about at all ([`listing_reviews`]). Each entry states the rating and the count
    /// of the reviews THAT source holds, and no address: this catalog holds no page of a
    /// listing's reviews at any source's own site, so the optional `sourceUrl` a client turns
    /// into a "read the reviews" link is absent.
    pub reviews: Option<ReviewSummary>,
}

impl Listing {
    /// The rating a client sorts and filters this listing by, read off the reviews its
    /// sources hold for it ([`average_customer_rating`]). A listing no source holds reviews
    /// of rates 0.
    pub fn average_customer_rating(&self) -> f64 {
        average_customer_rating(self.reviews.as_ref())
    }

    /// How many customer reviews the catalog holds of this listing
    /// ([`total_customer_reviews`]): the standing a search ranks it by where the sort key the
    /// request named ranks it alike with another match.
    pub fn total_customer_reviews(&self) -> i64 {
        total_customer_reviews(self.reviews.as_ref())
    }
}

/// A product in the seeded catalog.
#[derive(Debug, Clone, Default)]
pub struct Product {
    pub product_id: String,
    /// The listing whose `associatedEntities` name this product.
    pub listing_id: String,
    pub text: Localized,
    pub manufacturer: SellerInformation,
    /// The media record the catalog holds for this product's logo thumbnail: its listing's
    /// own, because the logo of a listing's product is that listing's logo.
    pub logo: LogoMedia,
    pub categories: Vec<Category>,
    pub highlights: Vec<String>,
    pub promotional_media: Vec<PromotionalMedia>,
    pub resources: Vec<Resource>,
    pub seller_engagements: Vec<SellerEngagement>,
    /// How a buyer can deploy or access this product. The SINGLE record of this
    /// product's fulfillment: `ListFulfillmentOptions` pages over these options and the
    /// `fulfillmentOptionSummaries` of `GetProduct`, `GetListing` and `SearchListings`
    /// are derived from them, so the detail and the summaries cannot disagree.
    pub fulfillment_options: Vec<FulfillmentOptionRecord>,
}

impl Product {
    /// Whether this product is deployed on AWS infrastructure, which is what
    /// `GetProductOutput$deployedOnAws` reports ("Indicates whether the product is deployed
    /// on AWS infrastructure").
    ///
    /// Derived from the product's OWN fulfillment options rather than stored beside them,
    /// exactly as its `fulfillmentOptionSummaries` are: whether anything of the product runs
    /// on AWS infrastructure is decided by how the product is delivered
    /// ([`deployment_status`]), so a stored value could claim a deployment the product's
    /// fulfillment contradicts — a SaaS product the seller hosts reporting that deployment
    /// does not apply to it, say.
    ///
    /// A product fulfilled several ways reports the strongest claim its options support:
    /// `DEPLOYED` when any option deploys it onto AWS, else `NOT_DEPLOYED` when any option
    /// delivers software the buyer does not deploy, else `NOT_APPLICABLE`. A product with no
    /// fulfillment option at all deploys nothing, so deployment does not apply to it.
    pub fn deployed_on_aws(&self) -> &'static str {
        let mut deployed = false;
        let mut not_deployed = false;
        for record in &self.fulfillment_options {
            match deployment_status(record.option_type()) {
                "DEPLOYED" => deployed = true,
                "NOT_DEPLOYED" => not_deployed = true,
                _ => {}
            }
        }
        if deployed {
            "DEPLOYED"
        } else if not_deployed {
            "NOT_DEPLOYED"
        } else {
            "NOT_APPLICABLE"
        }
    }

    /// This product's fulfillment options in `locale`, ordered by `fulfillmentOptionId`
    /// so every page of `ListFulfillmentOptions` is cut from one stable total order, each
    /// announced on `endpoint_base`
    /// ([`FulfillmentOptionRecord::announced`]).
    pub fn fulfillment_options(&self, locale: &str, endpoint_base: &str) -> Vec<FulfillmentOption> {
        let mut records: Vec<&FulfillmentOptionRecord> = self.fulfillment_options.iter().collect();
        records.sort_by(|a, b| a.id().cmp(b.id()));
        records
            .into_iter()
            .map(|record| record.announced(locale, endpoint_base))
            .collect()
    }

    /// The summary of each fulfillment option TYPE this product offers, one per distinct
    /// type in the order the options are paged over.
    ///
    /// `FulfillmentOptionSummary` summarises a type rather than an option, so two options
    /// of the same type (two AMI versions, say) summarise to one entry.
    pub fn fulfillment_option_summaries(&self) -> Vec<FulfillmentOptionSummary> {
        let mut records: Vec<&FulfillmentOptionRecord> = self.fulfillment_options.iter().collect();
        records.sort_by(|a, b| a.id().cmp(b.id()));
        let mut summaries: Vec<FulfillmentOptionSummary> = Vec::new();
        for record in records {
            if !summaries
                .iter()
                .any(|summary| summary.fulfillment_option_type == record.option_type())
            {
                summaries.push(record.summary());
            }
        }
        summaries
    }
}

/// An offer in the seeded catalog.
#[derive(Debug, Clone, Default)]
pub struct Offer {
    pub offer_id: String,
    /// The offer name in the default locale.
    pub offer_name: Option<String>,
    /// The offer name in each locale the catalog has a translation for.
    pub name_translations: BTreeMap<String, String>,
    pub expiration_time: Option<i64>,
    pub available_from_time: Option<i64>,
    pub seller_of_record: SellerInformation,
    pub product_ids: Vec<String>,
    pub offer_set_id: Option<String>,
    pub agreement_proposal_id: String,
    pub replacement_agreement_id: Option<String>,
    /// `GetOfferOutput$amendmentAgreementId`: "[t]he identifier of the existing agreement
    /// that this offer would amend", and `None` for an offer that amends none. It is also
    /// what the `AMENDMENT` badge of this offer restates
    /// ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::offer_badges`]).
    pub amendment_agreement_id: Option<String>,
    /// The compliance documents the SELLER OF RECORD of this offer publishes, keyed by the
    /// `CountryCode` whose regime requires them, as `GetOfferOutput$sellerComplianceDocuments`
    /// ("[c]ompliance documents provided by the seller") reports them. Read off what that
    /// seller publishes ([`seller_compliance_documents`]), so two offers of one seller can
    /// never disagree about its documents, and EMPTY for a seller that publishes none — the
    /// optional map is then absent rather than an empty object.
    ///
    /// Each document's `value` is the PATH of the page this emulator serves it at, stamped
    /// with the answering request's own authority when it is read
    /// ([`announced_compliance_documents`]), exactly as the document of a legal term is.
    pub seller_compliance_documents: BTreeMap<String, Vec<SellerComplianceDocument>>,
    /// How buyers are charged for this offer, which is what `OfferInformation$pricingModel`
    /// reports and one of the models the listing it belongs to restates.
    pub pricing_model: PricingModel,
    /// The billing dimensions this offer's pricing is expressed in — the units its pricing
    /// terms meter or size the entitlement by. `GetListingOutput$pricingUnits` is "[t]he
    /// pricing units that define the billing dimensions for offers associated with this
    /// listing", so they belong to the OFFER and the listing restates them
    /// ([`ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState::listing_pricing_units`]).
    pub pricing_units: Vec<PricingUnit>,
    pub visibility_scope: String,
}

impl Offer {
    /// The locale this offer's text is returned in: the preferred one when the catalog has
    /// a translation of the offer name, the default locale otherwise.
    pub fn content_locale(&self, preferred: &'static str) -> &'static str {
        if preferred == DEFAULT_LOCALE || self.name_translations.contains_key(preferred) {
            preferred
        } else {
            DEFAULT_LOCALE
        }
    }

    /// The offer name in `locale`, falling back to the default-locale name.
    pub fn name(&self, locale: &str) -> Option<String> {
        self.name_translations
            .get(locale)
            .cloned()
            .or_else(|| self.offer_name.clone())
    }
}

/// An offer set in the seeded catalog.
#[derive(Debug, Clone, Default)]
pub struct OfferSet {
    pub offer_set_id: String,
    pub offer_set_name: Option<String>,
    pub available_from_time: Option<i64>,
    pub expiration_time: Option<i64>,
    pub buyer_notes: Option<String>,
    pub seller_of_record: SellerInformation,
    pub offer_ids: Vec<String>,
    pub visibility_scope: String,
}

/// One row of `ListPurchaseOptions`: the wire summary plus the indexed facts
/// `PurchaseOptionFilter` filters on.
#[derive(Debug, Clone)]
pub struct PurchaseOptionEntry {
    pub summary: PurchaseOptionSummary,
    pub product_ids: Vec<String>,
    pub seller_profile_id: String,
    pub visibility_scope: String,
    pub availability_status: String,
}

/// Per-service state for com-amazonaws-marketplacediscovery-awsmarketplacediscovery. A handler reaches it through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// The catalog name stamped on every response that carries a `catalog` member.
    pub catalog: String,
    pub listings: BTreeMap<String, Listing>,
    pub products: BTreeMap<String, Product>,
    pub offers: BTreeMap<String, Offer>,
    pub offer_sets: BTreeMap<String, OfferSet>,
    /// The principal offers this catalog holds, the third kind of purchase option
    /// ([`principal_offers`]).
    pub principal_offers: BTreeMap<String, PrincipalOffer>,
    /// The terms attached to each principal offer, in the order `GetPrincipalOfferTerms`
    /// pages over them.
    pub principal_offer_terms: BTreeMap<String, Vec<PrincipalOfferTerm>>,
    /// The terms attached to each offer, in the order `GetOfferTerms` pages over them.
    pub offer_terms: BTreeMap<String, Vec<OfferTerm>>,
    /// The instant this catalog was seeded at, in seconds since the Unix epoch.
    ///
    /// The instant a stored fact of the catalog is dated from, for every date that is a fact
    /// about the CATALOG rather than about the read: when the engagement behind a case study
    /// ran, when a trust center published an update ([`listing_attributes`]). Read off the
    /// store rather than off the clock, so two reads of one record report one date.
    pub seeded_at: i64,
    /// The secret this store seals its pagination cursors under, drawn from the system's
    /// randomness when the store is created and never reported ([`PageCursorKey`], whose
    /// own `Debug` renders nothing of it, so this struct's does not either).
    ///
    /// Read by value — the key is `Copy` — so a paginated read can take it off the store
    /// and go on borrowing the records it is about to report in the same call.
    pub page_cursors: PageCursorKey,
}

impl Default for ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    fn default() -> Self {
        seed_catalog()
    }
}

impl ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// The listings a `searchText`/`filters` pair selects, in listing-id order.
    ///
    /// This is the match set BOTH search operations answer from: `SearchListings` orders and
    /// pages it and reports its size as `totalResults`, and `SearchFacets` counts facet
    /// values over it and reports the same size — so the two can never disagree about how
    /// many listings a query matches.
    ///
    /// `searchText` is a KEYWORD query: a listing matches when at least one of the query's
    /// terms ([`search_terms`]) occurs, case-insensitively, in the text that listing presents
    /// ([`Self::search_haystack`]) — so the words of a query need not appear verbatim, next to
    /// each other or in one member for the listing to be a match. A `searchText` carrying no
    /// term at all (absent, blank, punctuation only) selects every listing. `filters` then
    /// narrow the result per [`matches_every_search_filter`]. `Err` is that function's refusal
    /// message.
    pub fn search_matches(
        &self,
        preferred: &'static str,
        search_text: &str,
        filters: &[SearchFilter],
    ) -> Result<Vec<&Listing>, String> {
        // Refuse a malformed `filters` list BEFORE any listing is considered, so a request is
        // refused for what it says rather than for whether a listing happened to reach the
        // predicate below.
        validate_search_filters(filters)?;
        let terms = search_terms(search_text);
        let mut matches: Vec<&Listing> = Vec::new();
        for listing in self.listings.values() {
            if !terms.is_empty() {
                let haystack = self.search_haystack(listing, preferred);
                if !terms.iter().any(|term| haystack.contains(term)) {
                    continue;
                }
            }
            if !matches_every_search_filter(self, listing, filters)? {
                continue;
            }
            matches.push(listing);
        }
        Ok(matches)
    }

    /// The text one `searchText` term is matched against: everything the listing PRESENTS —
    /// its name and short description, the publisher it is sold by, the categories it is
    /// classified under, the fulfillment options, pricing models and pricing units it is sold
    /// through, and the products it associates with their manufacturers — lowercased.
    ///
    /// It is read off the listing's own summary projection ([`Self::listing_content`], which
    /// [`Self::listing_summary`] restates the same text from), so the text a keyword can
    /// match is exactly the text the client is shown for that listing and the two cannot
    /// drift. IDENTIFIERS are deliberately not part of it: an id is what `filters` select a
    /// listing by, while `searchText` is the keyword query over its content — and neither is
    /// any ADDRESS the summary announces, which is why the haystack needs no endpoint.
    pub fn search_haystack(&self, listing: &Listing, preferred: &'static str) -> String {
        let summary = self.listing_content(listing, preferred);
        let mut parts: Vec<String> = vec![
            summary.listing_name,
            summary.short_description,
            summary.publisher.display_name,
        ];
        parts.extend(
            summary
                .categories
                .into_iter()
                .map(|category| category.display_name),
        );
        parts.extend(
            summary
                .fulfillment_option_summaries
                .into_iter()
                .map(|option| option.display_name),
        );
        parts.extend(
            summary
                .pricing_models
                .into_iter()
                .map(|model| model.display_name),
        );
        parts.extend(
            summary
                .pricing_units
                .into_iter()
                .map(|unit| unit.display_name),
        );
        for entity in summary.associated_entities {
            if let Some(product) = entity.product {
                parts.push(product.product_name);
                parts.push(product.manufacturer.display_name);
            }
        }
        parts.join(" ").to_lowercase()
    }

    /// The listing summary `SearchListings` returns for `listing`, in `preferred` locale, as
    /// it is ANNOUNCED on `endpoint_base`.
    ///
    /// `logoThumbnailUrl` is the one member of a summary a client FETCHES rather than
    /// displays, so it has to lead back to this emulator: it is composed here from the
    /// record's own stored media ([`LogoMedia::announced`]) on the address this process
    /// answers requests at. The engagement
    /// forms a summary carries and the addresses its trust center summary names are announced
    /// the same way ([`catalog_pages`]). Every other member is the stored record's, unchanged
    /// ([`Self::listing_content`]) — the review summary included, which states what each
    /// source reports about the listing and no address ([`listing_reviews`]).
    pub fn listing_summary(
        &self,
        listing: &Listing,
        preferred: &'static str,
        endpoint_base: &str,
    ) -> ListingSummary {
        ListingSummary {
            logo_thumbnail_url: listing.logo.announced(endpoint_base),
            review_summary: listing.reviews.clone().unwrap_or_default(),
            trust_center_summary: self
                .listing_attributes(listing, listing.text.content_locale(preferred))
                .announced(endpoint_base)
                .trust_center_summary(),
            seller_engagements: Some(announced_engagements(
                &listing.seller_engagements,
                endpoint_base,
            )),
            ..self.listing_content(listing, preferred)
        }
    }

    /// The CONTENT of a listing's summary: every member that is the stored record's, in
    /// `preferred` locale.
    ///
    /// The members that are ADDRESSES this emulator serves are left at their stored form
    /// here, because what they are depends on the address this process answers requests at,
    /// which only [`Self::listing_summary`] is handed — so this projection
    /// is never served to a client on its own. It exists because the keyword haystack
    /// ([`Self::search_haystack`]) reads the summary's TEXT and no address.
    fn listing_content(&self, listing: &Listing, preferred: &'static str) -> ListingSummary {
        let locale = listing.text.content_locale(preferred);
        let text = listing.text.text(locale);
        ListingSummary {
            listing_id: listing.listing_id.clone(),
            listing_name: text.name.clone(),
            publisher: listing.publisher.clone(),
            fulfillment_option_summaries: self.listing_fulfillment_option_summaries(listing),
            catalog: self.catalog.clone(),
            short_description: text.short_description.clone(),
            logo_thumbnail_url: String::new(),
            categories: listing.categories.clone(),
            badges: self.listing_badges(listing),
            review_summary: ReviewSummary::default(),
            pricing_models: self.listing_pricing_models(listing),
            pricing_units: self.listing_pricing_units(listing),
            associated_entities: listing
                .product_ids
                .iter()
                .filter_map(|id| self.product_information(id, preferred))
                .map(|product| ListingSummaryAssociatedEntity {
                    product: Some(product),
                })
                .collect(),
            // The three summaries of what a client reads in full elsewhere: the trust
            // center and the case studies `ListListingAttributes` pages over, computed
            // from the one projection that read reports, and the use cases `GetListing`
            // reports with their descriptions. The trust center's own summary is filled
            // in by [`Self::listing_summary`], which is the projection a client is served.
            trust_center_summary: None,
            case_studies_summary: self
                .listing_attributes(listing, locale)
                .case_studies_summary(),
            use_case_summary: Some(UseCaseSummary {
                use_cases: listing
                    .use_cases
                    .iter()
                    .map(|entry| UseCaseSummaryEntry {
                        // `UseCaseSummaryEntry` carries the name and the identifier of a
                        // use case and no description, which is the one member
                        // `GetListing`'s own `UseCase` adds to it.
                        use_case: UseCaseInformation {
                            display_name: entry.use_case.display_name.clone(),
                            value: entry.use_case.value.clone(),
                        },
                    })
                    .collect(),
            }),
            // "The seller engagement options available for this listing": the listing's
            // own stored engagements, the same list `GetListing` reports.
            seller_engagements: Some(listing.seller_engagements.clone()),
            // "The payment protocols that the listing supports": those its products'
            // fulfillment options accept ([`api_fulfillment`]). An optional member is
            // emitted only where the record holds a value for it, so a listing no option of
            // which accepts one carries no member at all rather than an empty list.
            payment_protocols: {
                let protocols = self.listing_payment_protocols(listing);
                (!protocols.is_empty()).then_some(protocols)
            },
        }
    }

    /// The pricing models a listing reports: one per distinct pricing model of the OFFERS it
    /// associates, in offer order.
    ///
    /// `GetListingOutput$pricingModels` is "[t]he pricing models for offers associated with
    /// this listing" (`smithy_query(query="shape",shape="GetListingOutput")`), so the list
    /// is the de-duplicated union of those offers' own pricing rather than a second record
    /// beside them — a listing can no longer advertise a pricing model (a free tier, say) no
    /// offer a buyer can accept actually carries, nor omit one an offer of it does.
    pub fn listing_pricing_models(&self, listing: &Listing) -> Vec<PricingModel> {
        let mut models: Vec<PricingModel> = Vec::new();
        for offer in self.listing_offers(listing) {
            if !models
                .iter()
                .any(|held| held.pricing_model_type == offer.pricing_model.pricing_model_type)
            {
                models.push(offer.pricing_model.clone());
            }
        }
        models
    }

    /// The pricing units a listing reports: one per distinct billing dimension of the OFFERS
    /// it associates, in offer order.
    ///
    /// `GetListingOutput$pricingUnits` is "[t]he pricing units that define the billing
    /// dimensions for offers associated with this listing", so these are the dimensions those
    /// offers' pricing is expressed in ([`Offer::pricing_units`]), de-duplicated, and not a
    /// list that could claim a dimension none of them meters.
    pub fn listing_pricing_units(&self, listing: &Listing) -> Vec<PricingUnit> {
        let mut units: Vec<PricingUnit> = Vec::new();
        for offer in self.listing_offers(listing) {
            for unit in &offer.pricing_units {
                if !units
                    .iter()
                    .any(|held| held.pricing_unit_type == unit.pricing_unit_type)
                {
                    units.push(unit.clone());
                }
            }
        }
        units
    }

    /// The stored offers a listing associates, in the order the listing names them.
    fn listing_offers(&self, listing: &Listing) -> Vec<&Offer> {
        listing
            .offer_ids
            .iter()
            .filter_map(|offer_id| self.offers.get(offer_id))
            .collect()
    }

    /// The badges a listing reports: one per special attribute the listing's OWN records
    /// have, in [`LISTING_BADGE_DISPLAY_NAMES`] order.
    ///
    /// `GetListingOutput$badges` is "Badges indicating special attributes of the listing,
    /// such as free tier eligibility, free trial availability, or Quick Launch support" —
    /// each badge therefore RESTATES something the listing's products, offers and pricing
    /// already say, and is derived from them rather than stored beside them, where it could
    /// claim an attribute no record of the listing has (a Quick Launch badge on a listing
    /// whose products offer no quick-launchable fulfillment, say).
    ///
    /// What each badge type restates:
    ///
    /// * `QUICK_LAUNCH` — a product of the listing has a fulfillment option that supports
    ///   quick launch (`SaasFulfillmentOption$quickLaunch` is `ENABLED`).
    /// * `DEPLOYED_ON_AWS` — a product of the listing is `DEPLOYED` on AWS
    ///   (`Product$deployedOnAws`), which is what the `DEPLOYED_ON_AWS` search filter
    ///   matches a listing by.
    /// * `MULTI_PRODUCT` — the listing associates more than one product, the case
    ///   `GetListingOutput$integrationGuide` calls "a multi-product listing".
    /// * `FREE_TRIAL` — an offer the listing associates carries a free-trial pricing term
    ///   (`FreeTrialPricingTerm`: "enables customers to try the product before
    ///   purchasing").
    /// * `AWS_FREE_TIER` — the listing has a `FREE` pricing model, i.e. an offer a buyer
    ///   pays nothing for.
    pub fn listing_badges(&self, listing: &Listing) -> Vec<ListingBadge> {
        let products: Vec<&Product> = listing
            .product_ids
            .iter()
            .filter_map(|product_id| self.products.get(product_id))
            .collect();
        let quick_launch = products.iter().any(|product| {
            product
                .fulfillment_options
                .iter()
                .any(FulfillmentOptionRecord::supports_quick_launch)
        });
        let deployed_on_aws = products
            .iter()
            .any(|product| product.deployed_on_aws() == "DEPLOYED");
        let multi_product = listing.product_ids.len() > 1;
        let free_trial = listing.offer_ids.iter().any(|offer_id| {
            self.offer_terms.get(offer_id).is_some_and(|terms| {
                terms
                    .iter()
                    .any(|term| matches!(term, OfferTerm::freeTrialPricingTerm(_)))
            })
        });
        let free_tier = self
            .listing_pricing_models(listing)
            .iter()
            .any(|model| model.pricing_model_type == "FREE");

        LISTING_BADGE_DISPLAY_NAMES
            .iter()
            .filter(|(badge_type, _)| match *badge_type {
                "AWS_FREE_TIER" => free_tier,
                "DEPLOYED_ON_AWS" => deployed_on_aws,
                "FREE_TRIAL" => free_trial,
                "MULTI_PRODUCT" => multi_product,
                "QUICK_LAUNCH" => quick_launch,
                // A badge type the model gains later is not claimed until its attribute is
                // named here.
                _ => false,
            })
            .map(|(badge_type, display_name)| ListingBadge {
                badge_type: (*badge_type).to_string(),
                display_name: (*display_name).to_string(),
            })
            .collect()
    }

    /// The badges an OFFER reports: one per special attribute the offer's OWN record has,
    /// in [`PURCHASE_OPTION_BADGE_DISPLAY_NAMES`] order.
    ///
    /// `GetOfferOutput$badges` is "Badges indicating special attributes of the offer, such
    /// as private pricing, future dated, or replacement offer" and
    /// `PurchaseOptionSummary$badges` says the same of a purchase option — so a badge
    /// RESTATES something the stored offer already says, and is derived from it rather than
    /// stored beside it, where it could claim an attribute the offer does not have (an
    /// `AUTO_RENEW` badge on an offer with no renewal term, say) or omit one it does.
    ///
    /// What each badge type restates:
    ///
    /// * `PRIVATE_PRICING` — the offer's visibility scope is `PRIVATE`, the scope
    ///   `PurchaseOptionFilter$filterValues` calls "private offers and offer sets visible
    ///   to you".
    /// * `FUTURE_DATED` — the offer's `availableFromTime` ("when the purchase option became
    ///   available to the buyer") is still ahead of `now_secs`.
    /// * `REPLACEMENT_OFFER` — the offer carries a `replacementAgreementId`, "the identifier
    ///   of the existing agreement that this offer would replace".
    /// * `AMENDMENT` — the offer carries an `amendmentAgreementId`, "the identifier of the
    ///   existing agreement that this offer would amend", which is what the badge type itself
    ///   says of a purchase option: it "amends an existing agreement"
    ///   (`smithy_query(query="doc",shape="PurchaseOptionBadgeType")`).
    /// * `AUTO_RENEW` — the offer carries a `renewalTerm`, which "enables automatic agreement
    ///   renewal" (`smithy_query(query="shape",shape="RenewalTerm")`).
    pub fn offer_badges(&self, offer: &Offer, now_secs: i64) -> Vec<PurchaseOptionBadge> {
        purchase_option_badges(
            offer.visibility_scope == VISIBILITY_PRIVATE,
            future_dated(offer.available_from_time, now_secs),
            offer.replacement_agreement_id.is_some(),
            self.renews_automatically(&offer.offer_id),
            offer.amendment_agreement_id.is_some(),
        )
    }

    /// The badges an OFFER SET reports, derived the same way as an offer's.
    ///
    /// The set's own record carries its visibility scope and availability date, so
    /// `PRIVATE_PRICING` and `FUTURE_DATED` come from it. `REPLACEMENT_OFFER`, `AUTO_RENEW`
    /// and `AMENDMENT` are properties of the offers it bundles, and a badge on the SET claims
    /// its attribute of the whole bundle — so each is reported only when every bundled offer
    /// has it, and an empty set claims none.
    pub fn offer_set_badges(
        &self,
        offer_set: &OfferSet,
        now_secs: i64,
    ) -> Vec<PurchaseOptionBadge> {
        let offers: Vec<&Offer> = offer_set
            .offer_ids
            .iter()
            .filter_map(|offer_id| self.offers.get(offer_id))
            .collect();
        let every_offer = |predicate: &dyn Fn(&Offer) -> bool| {
            !offers.is_empty() && offers.iter().all(|offer| predicate(offer))
        };
        purchase_option_badges(
            offer_set.visibility_scope == VISIBILITY_PRIVATE,
            future_dated(offer_set.available_from_time, now_secs),
            every_offer(&|offer| offer.replacement_agreement_id.is_some()),
            every_offer(&|offer| self.renews_automatically(&offer.offer_id)),
            every_offer(&|offer| offer.amendment_agreement_id.is_some()),
        )
    }

    /// Whether the offer's terms include a renewal term, the term that "enables automatic
    /// agreement renewal".
    fn renews_automatically(&self, offer_id: &str) -> bool {
        self.offer_terms.get(offer_id).is_some_and(|terms| {
            terms
                .iter()
                .any(|term| matches!(term, OfferTerm::renewalTerm(_)))
        })
    }

    /// The fulfillment option summaries a LISTING reports: one per distinct fulfillment
    /// option type its associated products offer, in product order.
    ///
    /// A listing is fulfilled through its products, so its summaries are the de-duplicated
    /// union of theirs rather than a second record that could drift from them.
    pub fn listing_fulfillment_option_summaries(
        &self,
        listing: &Listing,
    ) -> Vec<FulfillmentOptionSummary> {
        let mut summaries: Vec<FulfillmentOptionSummary> = Vec::new();
        for product_id in &listing.product_ids {
            let Some(product) = self.products.get(product_id) else {
                continue;
            };
            for summary in product.fulfillment_option_summaries() {
                if !summaries
                    .iter()
                    .any(|seen| seen.fulfillment_option_type == summary.fulfillment_option_type)
                {
                    summaries.push(summary);
                }
            }
        }
        summaries
    }

    /// Summary information about a stored product, or `None` when no such product exists.
    pub fn product_information(
        &self,
        product_id: &str,
        preferred: &'static str,
    ) -> Option<ProductInformation> {
        let product = self.products.get(product_id)?;
        let locale = product.text.content_locale(preferred);
        Some(ProductInformation {
            product_id: product.product_id.clone(),
            product_name: product.text.text(locale).name.clone(),
            manufacturer: product.manufacturer.clone(),
        })
    }

    /// Summary information about a stored offer, or `None` when no such offer exists.
    pub fn offer_information(
        &self,
        offer_id: &str,
        preferred: &'static str,
    ) -> Option<OfferInformation> {
        let offer = self.offers.get(offer_id)?;
        let locale = offer.content_locale(preferred);
        Some(OfferInformation {
            offer_id: offer.offer_id.clone(),
            offer_name: offer.name(locale),
            seller_of_record: offer.seller_of_record.clone(),
        })
    }

    /// Whether this catalog publishes `proposal_id` as an agreement proposal a buyer can
    /// act on at `now_secs`.
    ///
    /// The proposal of an offer is what its acceptor passes on when it creates an
    /// agreement (`GetOfferOutput$agreementProposalId`), so the proposal is live exactly
    /// while the offer that published it is on sale: available from its
    /// `availableFromTime` ("the date and time when the purchase option becomes
    /// available") until its `expirationTime` passes ("when the purchase option expires
    /// and is no longer available for procurement") — the same two facts this catalog
    /// reports as a purchase option's `availabilityStatus` and its `FUTURE_DATED` badge,
    /// read here through those one writers. An offer with no expiration never expires.
    ///
    /// This is the one place another service asks the catalog about a proposal, so a
    /// proposal reachable here is one of an offer this catalog really holds rather than a
    /// reference nothing backs.
    pub fn holds_active_agreement_proposal(&self, proposal_id: &str, now_secs: i64) -> bool {
        self.offers.values().any(|offer| {
            offer.agreement_proposal_id == proposal_id
                && availability_status(offer.expiration_time, now_secs)
                    == AVAILABILITY_STATUS_AVAILABLE
                && !future_dated(offer.available_from_time, now_secs)
        })
    }

    /// Summary information about a stored offer set, or `None` when no such set exists.
    pub fn offer_set_information(&self, offer_set_id: &str) -> Option<OfferSetInformation> {
        let offer_set = self.offer_sets.get(offer_set_id)?;
        Some(OfferSetInformation {
            offer_set_id: offer_set.offer_set_id.clone(),
            seller_of_record: offer_set.seller_of_record.clone(),
        })
    }

    /// Every purchase option in the catalog, ordered by `purchaseOptionId`.
    ///
    /// A purchase option is not a record of its own: the model defines exactly three kinds —
    /// `OFFER`, `OFFERSET` and `PRINCIPAL_OFFER` (`PurchaseOptionType`) — so each row is
    /// projected from the stored offer, offer set or principal offer it names, and
    /// `availabilityStatus` is derived from `expirationTime` against `now_secs`.
    pub fn purchase_options(
        &self,
        now_secs: i64,
        preferred: &'static str,
    ) -> Vec<PurchaseOptionEntry> {
        let mut entries: Vec<PurchaseOptionEntry> = Vec::new();

        for offer in self.offers.values() {
            let product_ids = offer.product_ids.clone();
            entries.push(PurchaseOptionEntry {
                summary: PurchaseOptionSummary {
                    purchase_option_id: offer.offer_id.clone(),
                    catalog: self.catalog.clone(),
                    purchase_option_type: "OFFER".to_string(),
                    purchase_option_name: offer.name(offer.content_locale(preferred)),
                    available_from_time: offer.available_from_time.map(datetime),
                    expiration_time: offer.expiration_time.map(datetime),
                    seller_of_record: offer.seller_of_record.clone(),
                    badges: Some(self.offer_badges(offer, now_secs)),
                    associated_entities: self.offer_associated_entities(offer, preferred),
                },
                product_ids,
                seller_profile_id: offer.seller_of_record.seller_profile_id.clone(),
                visibility_scope: offer.visibility_scope.clone(),
                availability_status: availability_status(offer.expiration_time, now_secs)
                    .to_string(),
            });
        }

        for offer_set in self.offer_sets.values() {
            let mut product_ids: Vec<String> = Vec::new();
            let mut associated_entities: Vec<PurchaseOptionAssociatedEntity> = Vec::new();
            for offer_id in &offer_set.offer_ids {
                let Some(offer) = self.offers.get(offer_id) else {
                    continue;
                };
                for entity in self.offer_associated_entities(offer, preferred) {
                    if !product_ids.contains(&entity.product.product_id) {
                        product_ids.push(entity.product.product_id.clone());
                    }
                    associated_entities.push(entity);
                }
            }
            entries.push(PurchaseOptionEntry {
                summary: PurchaseOptionSummary {
                    purchase_option_id: offer_set.offer_set_id.clone(),
                    catalog: self.catalog.clone(),
                    purchase_option_type: "OFFERSET".to_string(),
                    purchase_option_name: offer_set.offer_set_name.clone(),
                    available_from_time: offer_set.available_from_time.map(datetime),
                    expiration_time: offer_set.expiration_time.map(datetime),
                    seller_of_record: offer_set.seller_of_record.clone(),
                    badges: Some(self.offer_set_badges(offer_set, now_secs)),
                    associated_entities,
                },
                product_ids,
                seller_profile_id: offer_set.seller_of_record.seller_profile_id.clone(),
                visibility_scope: offer_set.visibility_scope.clone(),
                availability_status: availability_status(offer_set.expiration_time, now_secs)
                    .to_string(),
            });
        }

        entries.extend(self.principal_offer_entries(now_secs, preferred));

        entries.sort_by(|a, b| {
            a.summary
                .purchase_option_id
                .cmp(&b.summary.purchase_option_id)
        });
        entries
    }

    /// One entity per product the offer covers, each carrying the offer and its offer set.
    fn offer_associated_entities(
        &self,
        offer: &Offer,
        preferred: &'static str,
    ) -> Vec<PurchaseOptionAssociatedEntity> {
        let offer_information = OfferInformation {
            offer_id: offer.offer_id.clone(),
            offer_name: offer.name(offer.content_locale(preferred)),
            seller_of_record: offer.seller_of_record.clone(),
        };
        let offer_set = offer
            .offer_set_id
            .as_deref()
            .and_then(|id| self.offer_set_information(id));
        offer
            .product_ids
            .iter()
            .filter_map(|id| self.product_information(id, preferred))
            .map(|product| PurchaseOptionAssociatedEntity {
                product,
                offer: offer_information.clone(),
                offer_set: offer_set.clone(),
            })
            .collect()
    }
}

/// The badge list a purchase option reports for the attributes its record has, in
/// [`PURCHASE_OPTION_BADGE_DISPLAY_NAMES`] order.
///
/// A badge type the model gains later is not claimed until its attribute is named here.
fn purchase_option_badges(
    private_pricing: bool,
    future_dated: bool,
    replacement_offer: bool,
    auto_renew: bool,
    amendment: bool,
) -> Vec<PurchaseOptionBadge> {
    PURCHASE_OPTION_BADGE_DISPLAY_NAMES
        .iter()
        .filter(|(badge_type, _)| match *badge_type {
            "PRIVATE_PRICING" => private_pricing,
            "FUTURE_DATED" => future_dated,
            "REPLACEMENT_OFFER" => replacement_offer,
            "AUTO_RENEW" => auto_renew,
            "AMENDMENT" => amendment,
            _ => false,
        })
        .map(|(badge_type, display_name)| purchase_option_badge(badge_type, display_name))
        .collect()
}

/// Whether a purchase option's availability date is still ahead of `now_secs`, which is
/// what its `FUTURE_DATED` badge restates. An option with no availability date became
/// available when it was created, so it is never future dated.
fn future_dated(available_from_time: Option<i64>, now_secs: i64) -> bool {
    available_from_time.is_some_and(|available_from| available_from > now_secs)
}

/// `AVAILABLE` until the expiration instant passes, `EXPIRED` after it; an option with no
/// expiration never expires.
///
/// Source: `PurchaseOptionFilter$filterValues` documentation — `AVAILABILITY_STATUS` is
/// `AVAILABLE` or `EXPIRED` — and `PurchaseOptionSummary$expirationTime`: "The date and
/// time when the purchase option expires and is no longer available for procurement".
pub fn availability_status(expiration_time: Option<i64>, now_secs: i64) -> &'static str {
    match expiration_time {
        Some(expires_at) if expires_at <= now_secs => AVAILABILITY_STATUS_EXPIRED,
        _ => AVAILABILITY_STATUS_AVAILABLE,
    }
}

/// The message this service's `ResourceNotFoundException` carries for a resource the
/// catalog does not hold: `"<Resource> not found"`, and nothing else.
///
/// The whole message is request-INDEPENDENT wherever an operation's recorded refusal
/// carries no identifier. Recorded behavior establishes that for the by-id reads: three
/// independent recordings of `GetListing` with three DIFFERENT well-formed but unknown
/// `listingId`s all answered the identical message "Listing not found", so the message
/// names only the kind of resource that was missing and discloses neither the requested
/// id nor the catalog it was looked up in. An operation whose recorded refusal DOES name
/// the identifier builds its message from [`not_found_message_naming_id`] instead.
///
/// `id_member` is the input member the lookup was made by (`"listingId"`,
/// `"offerSetId"`), and the resource is named [`resource_name`] spells it — the model's
/// own name for the resource, never English prose about it.
pub fn not_found_message(id_member: &str) -> String {
    format!("{} not found", resource_name(id_member))
}

/// The message a refusal that NAMES the identifier it was asked for carries:
/// [`not_found_message`]'s fixed text, then `": "`, then the identifier exactly as the
/// request spelled it — `"<Resource> not found: <id>"`.
///
/// Whether a refusal names the identifier is a property of the OPERATION, not of the id:
/// recorded behavior shows the attribute read of a listing (`ListListingAttributes`)
/// answering an absent id with the id appended, while the recorded by-id reads
/// (`GetListing`, `GetOfferSet`, `ListFulfillmentOptions`) answer with the fixed text
/// alone, which is what [`not_found_message`] serves. What this function fixes is the
/// variable part: it is ALWAYS the identifier taken verbatim from the request, never a
/// constant and never a value of this service's own, so a caller fanning one operation out
/// over several ids can tell WHICH id was missing.
pub fn not_found_message_naming_id(id_member: &str, id: &str) -> String {
    format!("{}: {id}", not_found_message(id_member))
}

/// The resource an id member identifies, named as the model names it: the member's name
/// without its `Id` suffix, in the upper-camel spelling of the shape family around it —
/// `offerSetId` gives `OfferSet`, the spelling of `OfferSetId` and `GetOfferSet`, and
/// `listingId` gives `Listing`.
///
/// Derived from the member name rather than written out per operation, so a refusal can
/// no longer re-spell a resource as prose ("Offer set"): the only name available here is
/// the modelled one. A member that does not end in `Id` is a member no lookup is made by,
/// and is named as it stands.
pub fn resource_name(id_member: &str) -> String {
    let name = id_member.strip_suffix("Id").unwrap_or(id_member);
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => id_member.to_string(),
    }
}

/// A wire timestamp from stored epoch seconds.
pub fn datetime(secs: i64) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs(secs)
}

/// The listing's average customer rating, derived from its review summary.
///
/// `ReviewSummary` carries one entry per review source, each with an `averageRating` and a
/// `totalReviews`, so the listing-level rating `sortBy=AVERAGE_CUSTOMER_RATING` and the
/// `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters order by is the review-count-weighted mean
/// of those sources. A listing with no reviews rates 0.
pub fn average_customer_rating(review_summary: Option<&ReviewSummary>) -> f64 {
    let Some(summary) = review_summary else {
        return 0.0;
    };
    let mut weighted = 0.0_f64;
    let mut reviews = 0.0_f64;
    for source in &summary.review_source_summaries {
        let Ok(rating) = source.average_rating.parse::<f64>() else {
            continue;
        };
        let count = if source.total_reviews > 0 {
            source.total_reviews as f64
        } else {
            continue;
        };
        weighted += rating * count;
        reviews += count;
    }
    if reviews > 0.0 {
        weighted / reviews
    } else {
        0.0
    }
}

/// How many customer reviews the catalog holds of a listing: what each of its review sources
/// reports in `totalReviews`, summed.
///
/// This is how far a record STANDS in the catalog — how much customer feedback is behind it —
/// which is a different figure from the rating that feedback averages to
/// ([`average_customer_rating`]): a record one customer rated 5.0 and a record five hundred
/// customers rated 5.0 report the same rating and nothing like the same standing. A listing no
/// source holds reviews of stands at 0.
pub fn total_customer_reviews(review_summary: Option<&ReviewSummary>) -> i64 {
    let Some(summary) = review_summary else {
        return 0;
    };
    summary
        .review_source_summaries
        .iter()
        .map(|source| source.total_reviews.max(0))
        .sum()
}

/// Resolve the locale a request asked for, before content availability is considered.
///
/// Per the `Locale` documentation: the value is one or two comma-separated BCP 47 tags,
/// `en` resolves to the service default `en-US`, an absent value means the default locale,
/// and an unsupported preferred tag with no supported fallback is a `ValidationException`.
/// The `Err` is the refusal message.
pub fn resolve_requested_locale(requested: Option<&str>) -> Result<&'static str, String> {
    let Some(requested) = requested else {
        return Ok(DEFAULT_LOCALE);
    };
    let mut tags = requested.split(',').map(str::trim).filter(|t| !t.is_empty());
    let Some(preferred) = tags.next() else {
        return Ok(DEFAULT_LOCALE);
    };
    if let Some(canonical) = canonical_locale(preferred) {
        return Ok(canonical);
    }
    // An unsupported preferred tag falls back to the second tag when that one is
    // supported, and is refused when it is not.
    match tags.next().and_then(canonical_locale) {
        Some(fallback) => Ok(fallback),
        None => Err(format!(
            "locale '{preferred}' is not a supported locale and no supported fallback locale was provided; supported locales are {}",
            SUPPORTED_LOCALES.join(", ")
        )),
    }
}

/// The supported locale a BCP 47 tag resolves to, or `None` when none does.
pub fn canonical_locale(tag: &str) -> Option<&'static str> {
    let tag = tag.trim();
    if tag.eq_ignore_ascii_case("en") {
        return Some(DEFAULT_LOCALE);
    }
    SUPPORTED_LOCALES
        .iter()
        .copied()
        .find(|supported| supported.eq_ignore_ascii_case(tag))
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState>)
}

// ---------------------------------------------------------------------------
// A member's modelled `@pattern` holds over the WHOLE value.
// ---------------------------------------------------------------------------

// Smithy specifies `@pattern` as a *find* — the expression has to match SOMEWHERE in the
// value — and the framework's input walk implements exactly that
// (`vendor/smithy-schema-server/src/constraints.rs`: "Smithy pattern semantics are a
// *find* … which is exactly `regex::Regex::is_match`"). AWS enforces the member's pattern
// over the whole value instead. For an expression a model ANCHORS with `^` / `$` the two
// readings coincide, so the walk already refuses exactly what AWS refuses, and every
// pattern-bearing member of this service is anchored
// (`smithy_query(query="shape",shape="ListingId,ProductId,OfferId,OfferSetId,Locale,NextToken,SearchFilterValue,PurchaseOptionFilterValue")`)
// except ONE: `SearchText`'s `[^\n]*`
// (`smithy_query(query="shape",shape="SearchText")`), which is *found* in every value
// there is — including one carrying a line feed, which as a whole it does not match. So
// `searchText`, the member `SearchFacetsInput` and `SearchListingsInput` both carry, is
// the member whose pattern this service has to check itself.
//
// NOTHING about constraint checking is reimplemented here: the member's own modelled
// expression is read off its schema, anchored, and re-declared in the framework's own form
// (a [`TraitMap`] carrying a [`PatternTrait`]) hung on a member schema of the same name,
// and the check is [`validate`] — the same walk the request boundary runs. Only the WORDING
// of the refusal is this service's own: recorded behavior answers this one with a sentence
// of its own rather than with a constraint clause (see [`validate_search_text`]).

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{validate, PatternTrait};
use std::sync::LazyLock;

/// This service's Smithy namespace, for the shadow member schema below.
const NAMESPACE: &str = "com.amazonaws.marketplacediscovery";

/// The `@pattern` the model declares for `searchText`, anchored at both ends so the WHOLE
/// value has to match it.
///
/// Read off the member's own schema (so it cannot drift from the model) and wrapped in a
/// non-capturing group that keeps a top-level alternation inside the anchors. `None` when
/// the model gives the member no pattern, which is nothing to check.
static ANCHORED_SEARCH_TEXT_PATTERN: LazyLock<Option<String>> = LazyLock::new(|| {
    let modelled =
        modelled_member_pattern(crate::ops::types::SEARCH_FACETS_INPUT_SCHEMA, "searchText")?;
    Some(format!("^(?:{modelled})$"))
});

/// `searchText`'s constraints for the whole-value walk: the anchored pattern, and nothing
/// else — the member's `@length` is enforced by the boundary walk already (and the expression below is borrowed from the
/// static above, which is what gives `PatternTrait::new` the `&'static str` it takes).
static SEARCH_TEXT_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    if let Some(anchored) = ANCHORED_SEARCH_TEXT_PATTERN.as_deref() {
        traits.insert(Box::new(PatternTrait::new(anchored)));
    }
    traits
});

/// The `searchText` member schema the walk reads: its name gives the violation path and its
/// trait map carries the constraint.
static M_SEARCH_TEXT: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.marketplacediscovery#WholeValueSearchText$searchText",
        NAMESPACE,
        "searchText",
    ),
    ShapeType::String,
    "searchText",
    0,
)
.with_traits(&SEARCH_TEXT_TRAITS);

/// The root of the shadow input the walk is driven over. Its member list is empty on
/// purpose: the walk visits what [`WholeValueSearchText`] WRITES, and a root struct schema
/// carries no member name, so it contributes no path segment.
static WHOLE_VALUE_SEARCH_TEXT_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.marketplacediscovery#WholeValueSearchText",
        NAMESPACE,
        "WholeValueSearchText",
    ),
    ShapeType::Structure,
    &[],
);

/// One request's `searchText`, written for the validating walk the way the codec writes a
/// string member.
struct WholeValueSearchText<'a> {
    search_text: &'a str,
}

impl SerializableStruct for WholeValueSearchText<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&M_SEARCH_TEXT, self.search_text)
    }
}

/// The member whose whole-value `@pattern` this service checks itself, as the refusal
/// below names it.
const SEARCH_TEXT_MEMBER: &str = "searchText";

/// Refuse a `searchText` whose WHOLE value does not match the member's modelled
/// `@pattern`, or pass it through.
///
/// The refusal is worded by THIS SERVICE rather than reported as a constraint clause:
/// recorded behavior answers a `searchText` carrying a line feed with the sentence
/// [`must_not_contain_newlines`] builds — fixed text naming the member, with no `N
/// validation error(s) detected` envelope, no echo of the submitted value and no mention
/// of the expression. The member's modelled class admits every character but the line feed
/// (`smithy_query(query="shape",shape="SearchText")`), so a line feed is the only way the
/// whole value can fall outside it, which is exactly what that sentence states.
///
/// `Err` is that message, so the caller answers it with the modelled
/// `ValidationException` (HTTP 400). An absent `searchText` is nothing to check.
pub fn validate_search_text(search_text: Option<&str>) -> Result<(), String> {
    let Some(search_text) = search_text else {
        return Ok(());
    };
    let violations = validate(
        &WholeValueSearchText { search_text },
        &WHOLE_VALUE_SEARCH_TEXT_SCHEMA,
    );
    if violations.is_empty() {
        return Ok(());
    }
    Err(must_not_contain_newlines(SEARCH_TEXT_MEMBER))
}

/// The sentence this service refuses a member carrying a line feed with: the member's
/// name and the rule it broke, and nothing of the request beyond that name.
///
/// Public so the handlers' own refusals and a test read the same sentence.
pub fn must_not_contain_newlines(member: &str) -> String {
    format!("{member} must not contain newlines")
}

/// The `@pattern` expression the model declares for one member of `input_schema`, or
/// `None` for a member it declares none for (or does not declare at all).
///
/// Public so a test can assert that the two inputs carrying `searchText` declare the same
/// expression, which is what makes checking one of them enough.
pub fn modelled_member_pattern(input_schema: &Schema, member: &str) -> Option<&'static str> {
    let member_schema = input_schema
        .members()
        .iter()
        .find(|candidate| candidate.member_name() == Some(member))?;
    let pattern = member_schema.traits()?.get(&PatternTrait::TRAIT_ID)?;
    Some(pattern.as_any().downcast_ref::<PatternTrait>()?.regex)
}

// ---------------------------------------------------------------------------
// The catalog's category taxonomy.
// ---------------------------------------------------------------------------

/// The catalog's category tree: one row per category as
/// `(taxonomy key, displayName, parent key)`, the parent being `None` for a top-level
/// category.
///
/// The key is the catalog's INTERNAL handle for a category — it never reaches the wire.
/// What a response carries is the identifier the catalog issues for that key
/// ([`category_id`]), because `Category$categoryId` is the category's machine-readable
/// identifier rather than a form of its display name.
///
/// Why the catalog owns a TREE rather than a flat list: `ListingFacet$parent` is "The
/// parent facet value for hierarchical facets, such as subcategories"
/// (`smithy_query(query="shape",shape="ListingFacet")`), so the `CATEGORY` facet is
/// hierarchical and a subcategory's facet value has to name the category it sits under.
/// `Category` itself models no parent member, so the nesting is the CATALOG's knowledge and
/// lives here, beside the records that carry the categories.
///
/// Source: the AWS Marketplace browse taxonomy — its top-level categories (Infrastructure
/// Software, Business Applications, Data Products, Machine Learning, DevOps, IoT,
/// Professional Services, Industries), the subcategories published under each of them, and
/// the sub-subcategories published under some of those (Data Analytics' Data Integration,
/// Data Preparation and Data Visualization; Financial Services Data's Market Data and
/// Reference Data). The keys are this catalog's own slugs; the nesting and the display names
/// are the taxonomy's. The tree is three levels deep, so a record classified at a leaf
/// carries a three-category path and a `CATEGORY` facet value can report a parent that
/// itself has one.
pub const CATEGORY_TAXONOMY: &[(&str, &str, Option<&str>)] = &[
    // Infrastructure Software and its subcategories.
    ("infrastructure-software", "Infrastructure Software", None),
    (
        "operating-systems",
        "Operating Systems",
        Some("infrastructure-software"),
    ),
    ("storage", "Storage", Some("infrastructure-software")),
    (
        "data-analytics",
        "Data Analytics",
        Some("infrastructure-software"),
    ),
    // Data Analytics' own subcategories: the taxonomy's third level.
    (
        "data-integration",
        "Data Integration",
        Some("data-analytics"),
    ),
    (
        "data-preparation",
        "Data Preparation",
        Some("data-analytics"),
    ),
    (
        "data-visualization",
        "Data Visualization",
        Some("data-analytics"),
    ),
    (
        "network-infrastructure",
        "Network Infrastructure",
        Some("infrastructure-software"),
    ),
    ("security", "Security", Some("infrastructure-software")),
    (
        "backup-recovery",
        "Backup and Recovery",
        Some("infrastructure-software"),
    ),
    (
        "high-performance-computing",
        "High Performance Computing",
        Some("infrastructure-software"),
    ),
    ("migration", "Migration", Some("infrastructure-software")),
    // Business Applications and its subcategories.
    ("business-applications", "Business Applications", None),
    ("crm", "CRM", Some("business-applications")),
    (
        "collaboration-productivity",
        "Collaboration and Productivity",
        Some("business-applications"),
    ),
    ("e-commerce", "eCommerce", Some("business-applications")),
    (
        "human-resources",
        "Human Resources",
        Some("business-applications"),
    ),
    (
        "it-business-management",
        "IT Business Management",
        Some("business-applications"),
    ),
    // Data Products and its subcategories.
    ("data-products", "Data Products", None),
    (
        "financial-services-data",
        "Financial Services Data",
        Some("data-products"),
    ),
    // Financial Services Data's own subcategories: the taxonomy's third level again, under
    // a different top-level category.
    (
        "market-data",
        "Market Data",
        Some("financial-services-data"),
    ),
    (
        "reference-data",
        "Reference Data",
        Some("financial-services-data"),
    ),
    (
        "healthcare-life-sciences-data",
        "Healthcare and Life Sciences Data",
        Some("data-products"),
    ),
    (
        "environmental-data",
        "Environmental Data",
        Some("data-products"),
    ),
    (
        "public-sector-data",
        "Public Sector Data",
        Some("data-products"),
    ),
    (
        "telecommunications-data",
        "Telecommunications Data",
        Some("data-products"),
    ),
    // Machine Learning and its subcategories.
    ("machine-learning", "Machine Learning", None),
    ("computer-vision", "Computer Vision", Some("machine-learning")),
    (
        "natural-language-processing",
        "Natural Language Processing",
        Some("machine-learning"),
    ),
    (
        "speech-recognition",
        "Speech Recognition",
        Some("machine-learning"),
    ),
    (
        "structured-data-ml",
        "Structured Data",
        Some("machine-learning"),
    ),
    // DevOps and its subcategories.
    ("devops", "DevOps", None),
    (
        "application-development",
        "Application Development",
        Some("devops"),
    ),
    (
        "agile-lifecycle-management",
        "Agile Lifecycle Management",
        Some("devops"),
    ),
    ("monitoring", "Monitoring", Some("devops")),
    ("source-control", "Source Control", Some("devops")),
    ("testing", "Testing", Some("devops")),
    (
        "infrastructure-as-code",
        "Infrastructure as Code",
        Some("devops"),
    ),
    // Internet of Things and its subcategories.
    ("iot", "Internet of Things", None),
    ("iot-analytics", "IoT Analytics", Some("iot")),
    (
        "iot-device-management",
        "IoT Device Management",
        Some("iot"),
    ),
    ("iot-edge-computing", "IoT Edge Computing", Some("iot")),
    // Professional Services and its subcategories.
    ("professional-services", "Professional Services", None),
    ("assessments", "Assessments", Some("professional-services")),
    (
        "implementation",
        "Implementation",
        Some("professional-services"),
    ),
    (
        "managed-services",
        "Managed Services",
        Some("professional-services"),
    ),
    ("training", "Training", Some("professional-services")),
    // Industries and its subcategories.
    ("industries", "Industries", None),
    ("financial-services", "Financial Services", Some("industries")),
    ("healthcare", "Healthcare", Some("industries")),
    (
        "media-entertainment",
        "Media and Entertainment",
        Some("industries"),
    ),
    ("retail", "Retail", Some("industries")),
    ("energy", "Energy", Some("industries")),
    (
        "telecommunications",
        "Telecommunications",
        Some("industries"),
    ),
    (
        "education-research",
        "Education and Research",
        Some("industries"),
    ),
    ("public-sector", "Public Sector", Some("industries")),
];

/// The namespace the catalog mints its category identifiers in: one fixed identifier of its
/// own, so the identifier a category is issued is the same on every boot.
const CATEGORY_ID_NAMESPACE: ::uuid::Uuid =
    ::uuid::Uuid::from_u128(0x6f4b_2c18_9e3a_4d57_b0c6_2a7d_85f1_e934);

/// The identifier this catalog issues for each category of its taxonomy, minted once.
///
/// `Category` models the identifier and the name as two different members — `categoryId` is
/// "The machine-readable identifier of the category" and `displayName` "The human-readable
/// name of the category" (`smithy_query(query="shape",shape="Category")`) — so the
/// identifier is the catalog's own opaque handle for the category and carries none of the
/// name it is displayed by: a client that persists one, or passes it back as a `CATEGORY`
/// filter value, handles an identifier of the shape this service issues rather than a form
/// of the text it renders. Minted as a name-based identifier over the taxonomy's own key, so
/// it is opaque yet stable across restarts and the same for every record classified under
/// that category.
static CATEGORY_IDS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    CATEGORY_TAXONOMY
        .iter()
        .map(|(key, _, _)| {
            (
                *key,
                ::uuid::Uuid::new_v5(&CATEGORY_ID_NAMESPACE, key.as_bytes()).to_string(),
            )
        })
        .collect()
});

/// The taxonomy row for `key`, or `None` for a key the taxonomy does not hold.
fn taxonomy_row(key: &str) -> Option<&'static (&'static str, &'static str, Option<&'static str>)>
{
    CATEGORY_TAXONOMY.iter().find(|(id, _, _)| *id == key)
}

/// The identifier the catalog issues for the taxonomy category `key`.
///
/// A key the taxonomy does not hold is identified by itself, which keeps
/// `Category$categoryId` (required, non-blank) satisfiable for a record classified under a
/// category added to the catalog before the taxonomy names it.
///
/// Public so a test — and any caller that has to name a category on the wire — asks the
/// catalog for the identifier rather than assuming one.
pub fn category_id(key: &str) -> String {
    CATEGORY_IDS
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map_or_else(|| key.to_string(), |(_, id)| id.clone())
}

/// The taxonomy key the issued identifier `category_id` names, or `None` for one this
/// catalog did not issue.
fn taxonomy_key(category_id: &str) -> Option<&'static str> {
    CATEGORY_IDS
        .iter()
        .find(|(_, id)| id == category_id)
        .map(|(key, _)| *key)
}

/// The taxonomy key of the category `key` sits under, or `None` when it is top-level (or
/// unknown).
///
/// This is the nesting itself, over the taxonomy's own keys: the catalog seeds records with
/// it, and [`category_parent`] answers the same question about the identifiers the wire
/// carries.
pub fn category_parent_key(key: &str) -> Option<&'static str> {
    taxonomy_row(key).and_then(|(_, _, parent)| *parent)
}

/// The identifier of the category the one `issued_id` names sits under, or `None` when it
/// sits at the top of the taxonomy (or was not issued by this catalog).
///
/// This is the value `ListingFacet$parent` carries for a `CATEGORY` facet value: the
/// PARENT'S value, which is itself a `CATEGORY` filter value.
pub fn category_parent(issued_id: &str) -> Option<String> {
    category_parent_key(taxonomy_key(issued_id)?).map(category_id)
}

/// The category record for the taxonomy key `key`: the identifier the catalog issues for it
/// and the taxonomy's display name.
///
/// A key the taxonomy does not hold is displayed by itself, which keeps
/// `Category$displayName` (required, non-blank) satisfiable for a record classified under a
/// category added to the catalog before the taxonomy names it.
pub fn taxonomy_category(key: &str) -> Category {
    Category {
        category_id: category_id(key),
        display_name: taxonomy_row(key)
            .map_or_else(|| key.to_string(), |(_, name, _)| (*name).to_string()),
    }
}

/// The categories a record classified under `leaves` carries: each category it is
/// classified under FIRST, followed by the categories that one is nested under, outward to
/// the top of the taxonomy, with no category repeated.
///
/// A record classified under a subcategory is classified under that subcategory's parents
/// too — browsing "Infrastructure Software" finds what is listed under "Storage" — so the
/// whole path, not the leaf alone, is what a listing or product carries. `Category` models
/// no parent member, so the order is what tells a client which of them the record is
/// actually classified under: the category it was classified under leads, and the ones it
/// inherits follow it.
pub fn classified_under(leaves: &[&str]) -> Vec<Category> {
    let mut path: Vec<Category> = Vec::new();
    for leaf in leaves {
        let mut walked: Vec<&str> = Vec::new();
        let mut cursor = Some(*leaf);
        while let Some(key) = cursor {
            if walked.contains(&key) {
                break;
            }
            walked.push(key);
            let category = taxonomy_category(key);
            if !path
                .iter()
                .any(|held| held.category_id == category.category_id)
            {
                path.push(category);
            }
            cursor = category_parent_key(key);
        }
    }
    path
}

// ---------------------------------------------------------------------------
// The seeded catalog.
// ---------------------------------------------------------------------------

fn seller(profile_id: &str, display_name: &str) -> SellerInformation {
    SellerInformation {
        seller_profile_id: profile_id.to_string(),
        display_name: display_name.to_string(),
    }
}

/// An AWS service a fulfillment option can be deployed to or integrated with.
fn aws_service(service_type: &str, display_name: &str, description: &str) -> AwsSupportedService {
    AwsSupportedService {
        supported_service_type: service_type.to_string(),
        display_name: display_name.to_string(),
        description: description.to_string(),
    }
}

/// A SaaS fulfillment option: the seller hosts the software and the buyer reaches it over
/// the web, so the option carries buyer-facing pages rather than a version.
///
/// `pages` says WHICH of them this record names — `fulfillmentUrl` ("The URL of the
/// seller's software registration landing page") and `launchUrl` ("The URL that a buyer uses
/// to launch the seller's SaaS product") are both optional, and each is announced, at the
/// address this emulator serves that page at, only for a record that names it
/// ([`FulfillmentOptionRecord::announced`]). `usage_instructions` ("Instructions on how to
/// access and use this SaaS product") is the seller's own text and likewise optional, so a
/// record that states none carries none.
fn saas_option(
    id: &str,
    pages: SaasServedPages,
    quick_launch: &str,
    usage_instructions: Option<&str>,
    available_from: i64,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::saasFulfillmentOption(
        SaasFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "SAAS".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("SAAS"),
            // Both addresses are filled in where the option is announced, from the address
            // this process answers requests at: a page is served HERE, and the address it is
            // served at is not known at seeding time.
            fulfillment_url: None,
            usage_instructions: usage_instructions.map(ToString::to_string),
            available_from_time: Some(datetime(available_from)),
            launch_url: None,
            quick_launch: quick_launch.to_string(),
            // "The AWS CloudFormation deployment templates available for this SaaS
            // product. The list is empty when no deployment templates are available" —
            // and no SaaS option of this catalog publishes one, so every one of them
            // reports the empty list rather than an absent member.
            deployment_templates: Vec::new(),
        },
    ))
    .serving(pages)
}

/// An Amazon Machine Image fulfillment option, with the operating systems it ships and
/// the instance type and EBS volumes recommended for running it.
fn ami_option(
    id: &str,
    name: &str,
    version: &str,
    architecture: &str,
    usage_instructions: &str,
    instance_type: &str,
    available_from: i64,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::amazonMachineImageFulfillmentOption(
        AmazonMachineImageFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_name: name.to_string(),
            fulfillment_option_version: Some(version.to_string()),
            fulfillment_option_type: "AMAZON_MACHINE_IMAGE".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name(
                "AMAZON_MACHINE_IMAGE",
            ),
            operating_systems: vec![AmazonMachineImageOperatingSystem {
                operating_system_family_name: "AMAZONLINUX".to_string(),
                operating_system_name: "Amazon Linux".to_string(),
                operating_system_version: Some("2023".to_string()),
            }],
            recommendation: Some(AmazonMachineImageRecommendation {
                instance_type: instance_type.to_string(),
                security_groups: Some(vec![AmazonMachineImageSecurityGroup {
                    protocol: "tcp".to_string(),
                    from_port: 443,
                    to_port: 443,
                    cidr_ip_addresses: vec!["0.0.0.0/0".to_string()],
                }]),
            }),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
            available_from_time: Some(datetime(available_from)),
            access_url_template: Some("https://{instance_dns}/".to_string()),
            architecture: architecture.to_string(),
            ami_alias: Some(format!("resolve:ssm:/aws/marketplace/{id}")),
            ebs_volume: Some(AmazonMachineImageEbsVolume {
                volume_types: vec!["gp3".to_string(), "io2".to_string()],
                iops: Some(3000),
            }),
            short_description: Some(format!("{name}, as an Amazon Machine Image.")),
        },
    ))
}

/// An AWS CloudFormation template fulfillment option.
fn cloudformation_option(
    id: &str,
    name: &str,
    version: &str,
    usage_instructions: &str,
    short_description: &str,
    available_from: i64,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::cloudFormationFulfillmentOption(
        CloudFormationFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_name: name.to_string(),
            fulfillment_option_type: "CLOUDFORMATION_TEMPLATE".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name(
                "CLOUDFORMATION_TEMPLATE",
            ),
            fulfillment_option_version: Some(version.to_string()),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
            available_from_time: Some(datetime(available_from)),
            // Both are addresses a buyer FETCHES — the rendered architecture diagram and
            // the template itself — and this catalog holds neither document for its
            // CloudFormation options, so neither member is reported rather than being
            // published at an address nothing answers at.
            architecture_diagram_url: None,
            deployment_template_url: None,
            short_description: Some(short_description.to_string()),
            long_description: Some(format!(
                "{short_description} The template provisions every resource the product \
                 needs in the buyer's own account."
            )),
        },
    ))
}

/// A container image fulfillment option, deployable to the container services it names.
fn container_option(
    id: &str,
    name: &str,
    version: &str,
    usage_instructions: &str,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::containerFulfillmentOption(
        ContainerFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_name: name.to_string(),
            fulfillment_option_type: "CONTAINER".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("CONTAINER"),
            fulfillment_option_version: Some(version.to_string()),
            operating_systems: Some(vec![ContainerOperatingSystem {
                operating_system_family_name: "DEBIAN".to_string(),
                operating_system_name: "Debian".to_string(),
            }]),
            aws_supported_services: Some(vec![
                aws_service("EKS", "Amazon EKS", "Elastic Kubernetes Service"),
                aws_service("ECS", "Amazon ECS", "Elastic Container Service"),
            ]),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
        },
    ))
}

/// A Helm chart fulfillment option, installed into the buyer's Kubernetes cluster.
fn helm_option(
    id: &str,
    name: &str,
    version: &str,
    usage_instructions: &str,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::helmFulfillmentOption(
        HelmFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_name: name.to_string(),
            fulfillment_option_type: "HELM".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("HELM"),
            fulfillment_option_version: Some(version.to_string()),
            operating_systems: Some(vec![HelmOperatingSystem {
                operating_system_family_name: "DEBIAN".to_string(),
                operating_system_name: "Debian".to_string(),
            }]),
            release_notes: Some(format!("Release notes for version {version}.")),
            aws_supported_services: Some(vec![aws_service(
                "EKS",
                "Amazon EKS",
                "Elastic Kubernetes Service",
            )]),
            usage_instructions: Some(usage_instructions.to_string()),
        },
    ))
}

/// An Amazon EKS add-on fulfillment option.
fn eks_add_on_option(
    id: &str,
    name: &str,
    version: &str,
    usage_instructions: &str,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::eksAddOnFulfillmentOption(
        EksAddOnFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_name: name.to_string(),
            fulfillment_option_type: "EKS_ADD_ON".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("EKS_ADD_ON"),
            fulfillment_option_version: Some(version.to_string()),
            operating_systems: Some(vec![EksAddOnOperatingSystem {
                operating_system_family_name: "AMAZONLINUX".to_string(),
                operating_system_name: "Amazon Linux".to_string(),
            }]),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
            aws_supported_services: Some(vec![aws_service(
                "EKS",
                "Amazon EKS",
                "Elastic Kubernetes Service",
            )]),
        },
    ))
}

/// An EC2 Image Builder component fulfillment option.
fn ec2_image_builder_option(
    id: &str,
    name: &str,
    version: &str,
    usage_instructions: &str,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(
        FulfillmentOption::ec2ImageBuilderComponentFulfillmentOption(
            Ec2ImageBuilderComponentFulfillmentOption {
                fulfillment_option_id: id.to_string(),
                fulfillment_option_name: name.to_string(),
                fulfillment_option_type: "EC2_IMAGE_BUILDER_COMPONENT".to_string(),
                fulfillment_option_display_name: fulfillment_option_display_name(
                    "EC2_IMAGE_BUILDER_COMPONENT",
                ),
                fulfillment_option_version: Some(version.to_string()),
                operating_systems: Some(vec![ContainerOperatingSystem {
                    operating_system_family_name: "AMAZONLINUX".to_string(),
                    operating_system_name: "Amazon Linux".to_string(),
                }]),
                aws_supported_services: Some(vec![aws_service(
                    "IMAGEBUILDER",
                    "EC2 Image Builder",
                    "Image pipeline service",
                )]),
                release_notes: Some(format!("Release notes for version {version}.")),
                usage_instructions: Some(usage_instructions.to_string()),
            },
        ),
    )
}

/// An AWS Data Exchange fulfillment option, delivering the data sets it names.
fn data_exchange_option(id: &str, data_set_arn: &str, description: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::dataExchangeFulfillmentOption(
        DataExchangeFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "DATA_EXCHANGE".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("DATA_EXCHANGE"),
            data_artifacts: Some(vec![DataArtifact {
                description: Some(description.to_string()),
                resource_arn: Some(data_set_arn.to_string()),
                resource_type: "DATA_SET".to_string(),
                data_classification: "PUBLIC".to_string(),
            }]),
        },
    ))
}

/// A professional services fulfillment option, which the model gives no deployment detail
/// beyond its identity and type.
fn professional_services_option(id: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::professionalServicesFulfillmentOption(
        ProfessionalServicesFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "PROFESSIONAL_SERVICES".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name(
                "PROFESSIONAL_SERVICES",
            ),
        },
    ))
}

/// A SageMaker algorithm fulfillment option, with the instance types recommended for
/// training and for inference.
fn sagemaker_algorithm_option(
    id: &str,
    version: &str,
    usage_instructions: &str,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::sageMakerAlgorithmFulfillmentOption(
        SageMakerAlgorithmFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "SAGEMAKER_ALGORITHM".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("SAGEMAKER_ALGORITHM"),
            fulfillment_option_version: Some(version.to_string()),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
            recommendation: Some(SageMakerAlgorithmRecommendation {
                recommended_batch_transform_instance_type: "ml.m5.xlarge".to_string(),
                recommended_realtime_inference_instance_type: Some("ml.g5.xlarge".to_string()),
                recommended_training_instance_type: "ml.p3.2xlarge".to_string(),
            }),
        },
    ))
}

/// A SageMaker model fulfillment option, with the content types its endpoint accepts.
fn sagemaker_model_option(
    id: &str,
    version: &str,
    usage_instructions: &str,
    content_types: &[&str],
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::sageMakerModelFulfillmentOption(
        SageMakerModelFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "SAGEMAKER_MODEL".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("SAGEMAKER_MODEL"),
            fulfillment_option_version: Some(version.to_string()),
            release_notes: Some(format!("Release notes for version {version}.")),
            usage_instructions: Some(usage_instructions.to_string()),
            recommendation: Some(SageMakerModelRecommendation {
                recommended_batch_transform_instance_type: "ml.m5.xlarge".to_string(),
                recommended_realtime_inference_instance_type: Some("ml.g5.xlarge".to_string()),
            }),
            supported_content_types: Some(
                content_types.iter().map(|t| (*t).to_string()).collect(),
            ),
            supported_response_mime_types: Some(vec!["application/json".to_string()]),
        },
    ))
}

/// An AWS RTB Fabric module fulfillment option: the buyer attaches the seller's module to
/// its own AWS RTB Fabric links.
///
/// `fulfillmentUrl` ("The URL where you complete fulfillment of the product after you
/// subscribe") is an address a BUYER follows rather than calls, and this catalog holds no
/// such page for a module, so the member is not reported rather than being published at an
/// address nothing answers at — exactly as a CloudFormation option's two document addresses
/// are not ([`cloudformation_option`]).
fn rtb_module_option(id: &str, usage_instructions: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::rtbModuleFulfillmentOption(
        RtbModuleFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "RTB_MODULE".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("RTB_MODULE"),
            usage_instructions: Some(usage_instructions.to_string()),
            fulfillment_url: None,
        },
    ))
}

/// An Amazon ECR Public fulfillment option: the buyer pulls the seller's container images
/// from Amazon ECR Public.
///
/// The `fulfillmentUrl` is left unreported for the reason [`rtb_module_option`] gives.
fn ecr_public_option(id: &str, usage_instructions: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::ecrPublicFulfillmentOption(
        EcrPublicFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "ECR_PUBLIC".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("ECR_PUBLIC"),
            usage_instructions: Some(usage_instructions.to_string()),
            fulfillment_url: None,
        },
    ))
}

/// A Data as a Service fulfillment option: the seller delivers the data to the buyer as a
/// service.
///
/// The `fulfillmentUrl` is left unreported for the reason [`rtb_module_option`] gives.
fn data_as_a_service_option(id: &str, usage_instructions: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::dataAsAServiceFulfillmentOption(
        DataAsAServiceFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "DATA_AS_A_SERVICE".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("DATA_AS_A_SERVICE"),
            usage_instructions: Some(usage_instructions.to_string()),
            fulfillment_url: None,
        },
    ))
}

/// An AWS VPC SSE Connect fulfillment option: the buyer reaches the seller's service from its
/// own VPC.
///
/// The `fulfillmentUrl` is left unreported for the reason [`rtb_module_option`] gives.
fn aws_vpc_sse_connect_option(id: &str, usage_instructions: &str) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::awsVpcSseConnectFulfillmentOption(
        AwsVpcSseConnectFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "AWS_VPC_SSE_CONNECT".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name(
                "AWS_VPC_SSE_CONNECT",
            ),
            usage_instructions: Some(usage_instructions.to_string()),
            fulfillment_url: None,
        },
    ))
}

/// The pricing model of type `model_type`, displayed by the one name the catalog displays
/// that type by ([`PRICING_MODEL_DISPLAY_NAMES`]), so two records can never disagree about
/// what a pricing model is called.
fn pricing_model(model_type: &str) -> PricingModel {
    PricingModel {
        pricing_model_type: model_type.to_string(),
        display_name: pricing_model_display_name(model_type),
    }
}

/// The pricing unit of type `unit_type`, displayed by the one name the catalog displays that
/// type by ([`PRICING_UNIT_DISPLAY_NAMES`]).
fn pricing_unit(unit_type: &str) -> PricingUnit {
    PricingUnit {
        pricing_unit_type: unit_type.to_string(),
        display_name: pricing_unit_display_name(unit_type),
    }
}

fn purchase_option_badge(badge_type: &str, display_name: &str) -> PurchaseOptionBadge {
    PurchaseOptionBadge {
        display_name: display_name.to_string(),
        badge_type: badge_type.to_string(),
    }
}

/// What the catalog's review sources report about a listing: the rating and the count each of
/// them states over the reviews IT holds.
///
/// `sourceUrl` is OPTIONAL and no entry carries one: it is "The URL where you can read the
/// reviews at their source", the page the source itself keeps for that listing, and this
/// catalog holds no such page at any source's site ([`listing_reviews`]).
///
/// `also_reported_by` is what the OTHER sources of [`REVIEW_SOURCES`] report about the same
/// listing, each as `(sourceId, averageRating, totalReviews)`: the catalog holds listings
/// whose reviews are aggregated from several sources, as `reviewSourceSummaries` ("Review
/// summaries from different sources, such as AWS Marketplace, G2, and PeerSpot") states.
///
/// Each source states its OWN rating, because `ReviewSourceSummary$averageRating` is "[t]he
/// average customer rating" OF THAT ENTRY, beside the `totalReviews` that entry reports
/// (`smithy_query(query="shape",shape="ReviewSourceSummary")`) — an average over the reviews
/// THAT source holds, which two sources holding different reviews of one listing have no
/// reason to agree on. So a source is stated with its own rating here rather than restating
/// another source's, and the listing-level rating the `AVERAGE_CUSTOMER_RATING` sort and the
/// `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters read ([`average_customer_rating`]) is a
/// genuine review-count-weighted mean across the sources rather than one source's value
/// repeated. A source holding none of this listing's reviews averages nothing, and states the
/// zero rating a listing nobody has reviewed states ([`UNREVIEWED`]).
fn reviews(
    average_rating: &str,
    total_reviews: i64,
    also_reported_by: &[(&str, &str, i64)],
) -> Option<ReviewSummary> {
    let (source_id, source_name) = REVIEW_SOURCE;
    let mut review_source_summaries = vec![ReviewSourceSummary {
        source_name: source_name.to_string(),
        source_id: source_id.to_string(),
        source_url: None,
        average_rating: average_rating.to_string(),
        total_reviews,
    }];
    for (source_id, average_rating, total_reviews) in also_reported_by {
        let Some(source_name) = review_source_name(source_id) else {
            continue;
        };
        review_source_summaries.push(ReviewSourceSummary {
            source_name: source_name.to_string(),
            source_id: (*source_id).to_string(),
            source_url: None,
            average_rating: (*average_rating).to_string(),
            total_reviews: *total_reviews,
        });
    }
    Some(ReviewSummary {
        review_source_summaries,
    })
}

fn text(name: &str, short_description: &str, long_description: &str) -> LocalizedText {
    LocalizedText {
        name: name.to_string(),
        short_description: short_description.to_string(),
        long_description: long_description.to_string(),
    }
}

/// The support channels of one record, as the resources its seller publishes report them
/// ([`seller_resources`]).
///
/// The telephone numbers the callers pass are in the `555-01xx` range reserved for fictional
/// use.
fn contacts<'a>(support_email: &'a str, support_phone: &'a str) -> SellerContacts<'a> {
    SellerContacts {
        support_email,
        support_phone,
    }
}

/// One promotional image of a record, held under `subject` — the record and which image of it
/// this is — which is what the page this emulator serves the image at is addressed by.
fn promotional_image(title: &str, subject: &str, description: &str) -> PromotionalMedia {
    PromotionalMedia::embeddedImage(PromotionalEmbeddedImage {
        title: title.to_string(),
        url: catalog_page_path(CatalogPageKind::PromotionalImage, subject),
        description: Some(description.to_string()),
    })
}

/// One promotional video of a record, held under `subject`: the video's own page and the two
/// stills of it (`preview`, `thumbnail`), each served by this emulator at a page of its own.
fn promotional_video(title: &str, subject: &str) -> PromotionalMedia {
    PromotionalMedia::embeddedVideo(PromotionalEmbeddedVideo {
        title: title.to_string(),
        url: catalog_page_path(CatalogPageKind::PromotionalVideo, subject),
        preview: catalog_page_path(
            CatalogPageKind::PromotionalVideoStill,
            &format!("{subject}/preview"),
        ),
        thumbnail: catalog_page_path(
            CatalogPageKind::PromotionalVideoStill,
            &format!("{subject}/thumbnail"),
        ),
        description: None,
    })
}

fn use_case(value: &str, display_name: &str, description: &str) -> UseCaseEntry {
    UseCaseEntry {
        use_case: UseCase {
            description: description.to_string(),
            display_name: display_name.to_string(),
            value: value.to_string(),
        },
    }
}

fn validity_term(id: &str, duration: &str, start: i64, end: i64) -> OfferTerm {
    OfferTerm::validityTerm(ValidityTerm {
        id: id.to_string(),
        r#type: "ValidityTerm".to_string(),
        agreement_duration: Some(duration.to_string()),
        agreement_start_date: Some(datetime(start)),
        agreement_end_date: Some(datetime(end)),
    })
}

/// A legal term, whose `documents` name the agreement document the buyer reads before it
/// accepts the offer: a page this emulator serves for that term ([`catalog_pages`]), stored as
/// that page's path so the read that reports it announces the answering request's own
/// authority.
fn legal_term(id: &str, document_type: &str) -> OfferTerm {
    OfferTerm::legalTerm(LegalTerm {
        id: id.to_string(),
        r#type: "LegalTerm".to_string(),
        documents: vec![DocumentItem {
            r#type: document_type.to_string(),
            url: catalog_page_path(
                CatalogPageKind::AgreementDocument,
                &format!("{id}/{document_type}"),
            ),
            version: Some("1".to_string()),
        }],
    })
}

fn support_term(id: &str, refund_policy: &str) -> OfferTerm {
    OfferTerm::supportTerm(SupportTerm {
        id: id.to_string(),
        r#type: "SupportTerm".to_string(),
        refund_policy: refund_policy.to_string(),
    })
}

/// A renewal term: the term that "enables automatic agreement renewal", and the record a
/// purchase option's `AUTO_RENEW` badge restates. `max_renewals` absent means unlimited
/// renewals (`RenewalTerm$maxRenewals`).
fn renewal_term(id: &str, max_renewals: Option<i32>) -> OfferTerm {
    OfferTerm::renewalTerm(RenewalTerm {
        id: id.to_string(),
        r#type: "RenewalTerm".to_string(),
        max_renewals,
        lockout_period: None,
        adjustment_deadline: None,
        price_increase: None,
        term_templates: None,
    })
}

fn recurring_payment_term(id: &str, price: &str) -> OfferTerm {
    OfferTerm::recurringPaymentTerm(RecurringPaymentTerm {
        id: id.to_string(),
        r#type: "RecurringPaymentTerm".to_string(),
        currency_code: "USD".to_string(),
        billing_period: "Monthly".to_string(),
        price: price.to_string(),
    })
}

/// A free-trial pricing term: the term that lets a buyer try the product before paying,
/// and the record the listing's `FREE_TRIAL` badge restates.
fn free_trial_term(id: &str, duration: &str, dimension: &str, display_name: &str, unit: &str) -> OfferTerm {
    OfferTerm::freeTrialPricingTerm(FreeTrialPricingTerm {
        id: id.to_string(),
        r#type: "FreeTrialPricingTerm".to_string(),
        duration: Some(duration.to_string()),
        grants: vec![GrantItem {
            dimension_key: dimension.to_string(),
            display_name: display_name.to_string(),
            description: None,
            dimension_labels: None,
            unit: unit.to_string(),
            max_quantity: None,
        }],
    })
}

fn usage_based_term(id: &str, dimension: &str, display_name: &str, unit: &str, price: &str) -> OfferTerm {
    OfferTerm::usageBasedPricingTerm(UsageBasedPricingTerm {
        id: id.to_string(),
        r#type: "UsageBasedPricingTerm".to_string(),
        currency_code: "USD".to_string(),
        rate_cards: vec![UsageBasedRateCardItem {
            rate_card: vec![RateCardItem {
                dimension_key: dimension.to_string(),
                display_name: display_name.to_string(),
                description: None,
                dimension_labels: None,
                unit: unit.to_string(),
                price: price.to_string(),
                // "The price overrides for the dimension in individual AWS Regions": this
                // catalog prices every dimension the same in every Region, so the list is
                // empty rather than absent.
                regional_prices: Vec::new(),
            }],
        }],
    })
}

/// The `agreementProposalId` the offer of catalog row `sequence`/`slug` publishes.
///
/// `GetOfferOutput$agreementProposalId` is "[a]n encoded string to be passed by the
/// acceptor of the terms when creating an agreement", so the acceptor hands this value
/// to the agreement API as its `agreementProposalIdentifier` — a member whose shape is
/// `@pattern(^(at-|ap-)[A-Za-z0-9]+$)`, i.e. the `ap-` prefix followed by letters and
/// digits only. The identifier is therefore the row's sequence and slug with the slug's
/// separators dropped: an identifier a buyer reads out of this catalog is one the API it
/// is to be passed to accepts, and the catalog's own shape (`AgreementResourceId`,
/// `@pattern(^[A-Za-z0-9_/-]+$)`, `@length(1..64)`) admits it.
pub(crate) fn agreement_proposal_id(sequence: usize, slug: &str) -> String {
    let slug: String = slug.chars().filter(char::is_ascii_alphanumeric).collect();
    format!("ap-{sequence:04}{slug}")
}

/// Build the catalog the emulator serves.
///
/// Timestamps are relative to the instant the catalog is seeded, so the expired offer is
/// expired and the live ones are live however long the process has been running.
#[allow(clippy::too_many_lines)]
fn seed_catalog() -> ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    let now = now_secs();
    let year_ago = now - 365 * DAY;
    let next_year = now + 365 * DAY;
    let month_ago = now - 30 * DAY;
    let next_month = now + 30 * DAY;

    let mut state = ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
        catalog: "AWSMarketplace".to_string(),
        listings: BTreeMap::new(),
        products: BTreeMap::new(),
        offers: BTreeMap::new(),
        offer_sets: BTreeMap::new(),
        principal_offers: BTreeMap::new(),
        principal_offer_terms: BTreeMap::new(),
        offer_terms: BTreeMap::new(),
        seeded_at: now,
        // One key per store, from the system's randomness: see `PageCursorKey`.
        page_cursors: PageCursorKey::new(),
    };

    // ---- l-0001-analytics ------------------------------------------------
    let acme = seller("sp-acme", "Acme Software");
    let mut analytics_text = Localized {
        default: text(
            "Acme Analytics Suite",
            "Self-service analytics and dashboards for operational data.",
            "Acme Analytics Suite collects, models and visualises operational data. It ships \
             connectors for relational databases, object storage and streaming sources, and \
             a dashboard builder for business users.",
        ),
        translations: BTreeMap::new(),
    };
    analytics_text.translations.insert(
        "fr".to_string(),
        text(
            "Suite d'analyse Acme",
            "Analyse en libre-service et tableaux de bord pour les donnees operationnelles.",
            "La Suite d'analyse Acme collecte, modelise et visualise les donnees \
             operationnelles, avec des connecteurs pour les bases relationnelles, le stockage \
             objet et les flux.",
        ),
    );
    analytics_text.translations.insert(
        "ja".to_string(),
        text(
            "Acme Analytics Suite (JA)",
            "運用データ向けのセルフサービス分析とダッシュボード。",
            "Acme Analytics Suite は運用データを収集し、モデル化し、可視化します。",
        ),
    );
    state.listings.insert(
        "l-0001-analytics".to_string(),
        Listing {
            listing_id: "l-0001-analytics".to_string(),
            text: analytics_text,
            logo: LogoMedia::of_listing("l-0001-analytics"),
            integration_guide: Some(catalog_page_path(
                CatalogPageKind::IntegrationGuide,
                "l-0001-analytics",
            )),
            categories: classified_under(&["business-applications", "data-products"]),
            highlights: vec![
                "Connects to 40 data sources".to_string(),
                "Row-level access control".to_string(),
            ],
            product_ids: vec!["p-0001-analytics-core".to_string()],
            offer_ids: vec![
                "o-0001-analytics-annual".to_string(),
                "o-0002-analytics-usage".to_string(),
            ],
            publisher: acme.clone(),
            promotional_media: vec![promotional_image(
                "Dashboard builder",
                "l-0001-analytics/dashboard",
                "Building a dashboard from a modelled data source.",
            )],
            resources: seller_resources(
                "sp-acme",
                &contacts("support@example.com", "+1-206-555-0101"),
                "l-0001-analytics",
            ),
            seller_engagements: seller_engagements("sp-acme", "l-0001-analytics"),
            use_cases: vec![use_case(
                "operational-reporting",
                "Operational reporting",
                "Publish scheduled operational reports to business teams.",
            )],
            // The marketplace's own source holds 120 reviews of this listing and states the
            // rating it averages over them; this listing's reviews are aggregated from an
            // outside source as well, which reports a count and a rating of its own
            // ([`reviews`]). Neither entry names an address: this catalog holds no page of
            // this listing's reviews at either source's site.
            reviews: reviews("4.6", 120, &[("G2", "4.4", 46)]),
        },
    );
    let mut analytics_product_text = Localized {
        default: text(
            "Acme Analytics Core",
            "The hosted analytics engine behind the Acme Analytics Suite.",
            "Acme Analytics Core is the multi-tenant query and modelling engine that backs \
             every Acme Analytics Suite dashboard.",
        ),
        translations: BTreeMap::new(),
    };
    analytics_product_text.translations.insert(
        "fr".to_string(),
        text(
            "Acme Analytics Core (FR)",
            "Le moteur d'analyse heberge de la Suite d'analyse Acme.",
            "Acme Analytics Core est le moteur de requete et de modelisation multi-locataire.",
        ),
    );
    state.products.insert(
        "p-0001-analytics-core".to_string(),
        Product {
            product_id: "p-0001-analytics-core".to_string(),
            listing_id: "l-0001-analytics".to_string(),
            text: analytics_product_text,
            manufacturer: acme.clone(),
            logo: LogoMedia::of_listing("l-0001-analytics"),
            categories: classified_under(&["business-applications"]),
            highlights: vec!["Hosted by the seller".to_string()],
            promotional_media: vec![promotional_image(
                "Query engine",
                "p-0001-analytics-core/engine",
                "The modelling layer of Acme Analytics Core.",
            )],
            resources: seller_resources(
                "sp-acme",
                &contacts("support@example.com", "+1-206-555-0101"),
                "p-0001-analytics-core",
            ),
            seller_engagements: seller_engagements("sp-acme", "p-0001-analytics-core"),
            fulfillment_options: vec![
                saas_option(
                    &issued_fulfillment_option_id("0001-analytics-saas"),
                    SaasServedPages {
                        registration: true,
                        launch: true,
                    },
                    "ENABLED",
                    Some(
                        "Register with your AWS account, then invite your analysts from the \
                         Acme console.",
                    ),
                    available_for_fulfillment_since(1),
                )
                .translate(
                    "fr",
                    "Inscrivez-vous avec votre compte AWS, puis invitez vos analystes depuis \
                     la console Acme.",
                ),
                api_option(
                    &issued_fulfillment_option_id("0002-analytics-api"),
                    "Call the Acme Analytics REST API with the key issued at registration.",
                    vec![aws_service(
                        "APIGATEWAY",
                        "Amazon API Gateway",
                        "Fronts the Acme Analytics REST API.",
                    )],
                    available_for_fulfillment_since(1),
                    // The one option of this catalog an agent can transact with: it accepts
                    // the x402 payment protocol, which is what its listing reports as a
                    // payment protocol it supports.
                    ApiAccess {
                        api_type: "MCP_SERVER",
                        quick_launch: "ENABLED",
                        payment_protocols: &["X402"],
                    },
                ),
            ],
        },
    );
    state.offers.insert(
        "o-0001-analytics-annual".to_string(),
        Offer {
            offer_id: "o-0001-analytics-annual".to_string(),
            offer_name: Some("Acme Analytics Suite — annual contract".to_string()),
            name_translations: BTreeMap::from([(
                "fr".to_string(),
                "Suite d'analyse Acme — contrat annuel".to_string(),
            )]),
            expiration_time: Some(next_year),
            available_from_time: Some(year_ago),
            seller_of_record: acme.clone(),
            product_ids: vec!["p-0001-analytics-core".to_string()],
            offer_set_id: Some("os-0001-analytics".to_string()),
            agreement_proposal_id: agreement_proposal_id(1, "analytics-annual"),
            replacement_agreement_id: None,
            amendment_agreement_id: None,
            seller_compliance_documents: seller_compliance_documents("sp-acme"),
            pricing_model: pricing_model("CONTRACT"),
            // The dimension the contract is sized in: its free-trial grant and its
            // recurring payment are both counted in active users.
            pricing_units: vec![pricing_unit("USERS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0001-analytics-annual".to_string(),
        vec![
            validity_term("t-0001-validity", "P365D", year_ago, next_year),
            free_trial_term(
                "t-0001-free-trial",
                "P14D",
                "ActiveUser",
                "Active user",
                "Users",
            ),
            recurring_payment_term("t-0001-recurring", "1200.00"),
            // An annual contract that renews automatically, which is what this offer's
            // AUTO_RENEW badge restates.
            renewal_term("t-0001-renewal", Some(3)),
            legal_term("t-0001-legal", "StandardEula"),
            support_term("t-0001-support", "Pro-rated refunds within 30 days."),
        ],
    );
    state.offers.insert(
        "o-0002-analytics-usage".to_string(),
        Offer {
            offer_id: "o-0002-analytics-usage".to_string(),
            offer_name: Some("Acme Analytics Suite — pay as you go".to_string()),
            name_translations: BTreeMap::new(),
            expiration_time: Some(next_year),
            available_from_time: Some(next_month),
            seller_of_record: acme.clone(),
            product_ids: vec!["p-0001-analytics-core".to_string()],
            offer_set_id: Some("os-0001-analytics".to_string()),
            agreement_proposal_id: agreement_proposal_id(2, "analytics-usage"),
            replacement_agreement_id: Some("ag-0001-analytics-legacy".to_string()),
            amendment_agreement_id: None,
            seller_compliance_documents: seller_compliance_documents("sp-acme"),
            pricing_model: pricing_model("USAGE"),
            // The dimension its rate card meters: active users.
            pricing_units: vec![pricing_unit("USERS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0002-analytics-usage".to_string(),
        vec![
            validity_term("t-0002-validity", "P30D", next_month, next_year),
            usage_based_term("t-0002-usage", "ActiveUser", "Active user", "Users", "12.00"),
            legal_term("t-0002-legal", "StandardEula"),
        ],
    );
    state.offer_sets.insert(
        "os-0001-analytics".to_string(),
        OfferSet {
            offer_set_id: "os-0001-analytics".to_string(),
            offer_set_name: Some("Acme Analytics Suite purchase options".to_string()),
            available_from_time: Some(year_ago),
            expiration_time: Some(next_year),
            buyer_notes: Some("Annual contract or pay as you go.".to_string()),
            seller_of_record: acme,
            offer_ids: vec![
                "o-0001-analytics-annual".to_string(),
                "o-0002-analytics-usage".to_string(),
            ],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );

    // ---- l-0002-firewall -------------------------------------------------
    let nimbus = seller("sp-nimbus", "Nimbus Networks");
    let mut firewall_text = Localized {
        default: text(
            "Nimbus Cloud Firewall",
            "Stateful network firewall appliance for VPC perimeters.",
            "Nimbus Cloud Firewall inspects north-south traffic at the VPC perimeter with \
             stateful rules, intrusion detection and centralised policy management.",
        ),
        translations: BTreeMap::new(),
    };
    firewall_text.translations.insert(
        "fr".to_string(),
        text(
            "Pare-feu cloud Nimbus",
            "Pare-feu reseau avec etat pour les peripheries de VPC.",
            "Le pare-feu cloud Nimbus inspecte le trafic nord-sud a la peripherie du VPC.",
        ),
    );
    state.listings.insert(
        "l-0002-firewall".to_string(),
        Listing {
            listing_id: "l-0002-firewall".to_string(),
            text: firewall_text,
            logo: LogoMedia::of_listing("l-0002-firewall"),
            integration_guide: None,
            categories: classified_under(&["network-infrastructure"]),
            highlights: vec!["Deep packet inspection".to_string()],
            product_ids: vec!["p-0002-firewall-appliance".to_string()],
            offer_ids: vec!["o-0003-firewall-hourly".to_string()],
            publisher: nimbus.clone(),
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-nimbus",
                &contacts("help@example.com", "+1-206-555-0102"),
                "l-0002-firewall",
            ),
            seller_engagements: seller_engagements("sp-nimbus", "l-0002-firewall"),
            use_cases: vec![use_case(
                "perimeter-security",
                "Perimeter security",
                "Filter inbound and outbound traffic at the VPC edge.",
            )],
            reviews: reviews(
                "4.1",
                58,
                &[("G2", "3.9", 31), ("PEERSPOT", "4.3", 12)],
            ),
        },
    );
    state.products.insert(
        "p-0002-firewall-appliance".to_string(),
        Product {
            product_id: "p-0002-firewall-appliance".to_string(),
            listing_id: "l-0002-firewall".to_string(),
            text: Localized {
                default: text(
                    "Nimbus Firewall Appliance",
                    "The Nimbus firewall, delivered as an Amazon Machine Image.",
                    "The Nimbus Firewall Appliance runs on EC2 and is managed from the Nimbus \
                     console.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: nimbus.clone(),
            logo: LogoMedia::of_listing("l-0002-firewall"),
            categories: classified_under(&["network-infrastructure"]),
            highlights: vec!["Runs in your account".to_string()],
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-nimbus",
                &contacts("help@example.com", "+1-206-555-0102"),
                "p-0002-firewall-appliance",
            ),
            seller_engagements: seller_engagements("sp-nimbus", "p-0002-firewall-appliance"),
            fulfillment_options: vec![
                ami_option(
                    &issued_fulfillment_option_id("0003-firewall-ami"),
                    "Nimbus Firewall Appliance 7.2",
                    "7.2.1",
                    "x86_64",
                    "Launch the AMI into the inspection subnet, then adopt the instance from \
                     the Nimbus console.",
                    "c6i.2xlarge",
                    available_for_fulfillment_since(2),
                ),
                cloudformation_option(
                    &issued_fulfillment_option_id("0004-firewall-cfn"),
                    "Nimbus Firewall reference architecture",
                    "7.2.1",
                    "Deploy the stack into the VPC whose edge you want inspected.",
                    "A highly available pair of firewall appliances behind a Gateway Load \
                     Balancer.",
                    available_for_fulfillment_since(2),
                ),
                ec2_image_builder_option(
                    &issued_fulfillment_option_id("0005-firewall-component"),
                    "Nimbus Firewall hardening component",
                    "7.2.1",
                    "Add the component to an Image Builder recipe to bake the firewall agent \
                     into your own image.",
                ),
            ],
        },
    );
    state.offers.insert(
        "o-0003-firewall-hourly".to_string(),
        Offer {
            offer_id: "o-0003-firewall-hourly".to_string(),
            offer_name: Some("Nimbus Cloud Firewall — hourly".to_string()),
            name_translations: BTreeMap::new(),
            expiration_time: Some(next_year),
            available_from_time: Some(year_ago),
            seller_of_record: nimbus,
            product_ids: vec!["p-0002-firewall-appliance".to_string()],
            offer_set_id: None,
            agreement_proposal_id: agreement_proposal_id(3, "firewall-hourly"),
            replacement_agreement_id: None,
            amendment_agreement_id: None,
            seller_compliance_documents: seller_compliance_documents("sp-nimbus"),
            pricing_model: pricing_model("USAGE"),
            // The dimension its rate card meters: protected hosts.
            pricing_units: vec![pricing_unit("HOSTS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0003-firewall-hourly".to_string(),
        vec![
            validity_term("t-0003-validity", "P365D", year_ago, next_year),
            usage_based_term("t-0003-usage", "ProtectedHost", "Protected host", "Hosts", "0.40"),
        ],
    );

    // ---- l-0003-datafeed -------------------------------------------------
    let orion = seller("sp-orion", "Orion Data");
    state.listings.insert(
        "l-0003-datafeed".to_string(),
        Listing {
            listing_id: "l-0003-datafeed".to_string(),
            text: Localized {
                default: text(
                    "Orion Market Data Feed",
                    "End-of-day and intraday reference prices for listed equities.",
                    "The Orion Market Data Feed delivers end-of-day and intraday reference \
                     prices for listed equities through AWS Data Exchange.",
                ),
                translations: BTreeMap::new(),
            },
            logo: LogoMedia::of_listing("l-0003-datafeed"),
            integration_guide: None,
            categories: classified_under(&["data-products"]),
            highlights: vec!["Covers 40 exchanges".to_string()],
            product_ids: vec!["p-0003-datafeed-equities".to_string()],
            offer_ids: vec!["o-0004-datafeed-contract".to_string()],
            publisher: orion.clone(),
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-orion",
                &contacts("data@example.com", "+1-206-555-0103"),
                "l-0003-datafeed",
            ),
            seller_engagements: seller_engagements("sp-orion", "l-0003-datafeed"),
            use_cases: vec![use_case(
                "portfolio-valuation",
                "Portfolio valuation",
                "Value portfolios against end-of-day reference prices.",
            )],
            reviews: reviews("3.8", 11, &[("PEERSPOT", "0.0", 0)]),
        },
    );
    state.products.insert(
        "p-0003-datafeed-equities".to_string(),
        Product {
            product_id: "p-0003-datafeed-equities".to_string(),
            listing_id: "l-0003-datafeed".to_string(),
            text: Localized {
                default: text(
                    "Orion Equities Reference Prices",
                    "Reference price data set for listed equities.",
                    "A daily data set of reference prices for listed equities, delivered as \
                     Parquet through AWS Data Exchange.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: orion.clone(),
            logo: LogoMedia::of_listing("l-0003-datafeed"),
            categories: classified_under(&["data-products"]),
            highlights: vec!["Parquet and CSV".to_string()],
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-orion",
                &contacts("data@example.com", "+1-206-555-0103"),
                "p-0003-datafeed-equities",
            ),
            seller_engagements: seller_engagements("sp-orion", "p-0003-datafeed-equities"),
            fulfillment_options: vec![data_exchange_option(
                &issued_fulfillment_option_id("0006-datafeed-dataset"),
                "arn:aws:dataexchange:us-east-1::data-sets/orion-equities-reference-prices",
                "Daily reference prices for listed equities, as Parquet and CSV.",
            )],
        },
    );
    state.offers.insert(
        "o-0004-datafeed-contract".to_string(),
        Offer {
            offer_id: "o-0004-datafeed-contract".to_string(),
            offer_name: Some("Orion Market Data Feed — private pricing".to_string()),
            name_translations: BTreeMap::new(),
            // Already past: this is the catalog's EXPIRED purchase option.
            expiration_time: Some(month_ago),
            available_from_time: Some(year_ago),
            seller_of_record: orion,
            product_ids: vec!["p-0003-datafeed-equities".to_string()],
            offer_set_id: None,
            agreement_proposal_id: agreement_proposal_id(4, "datafeed-contract"),
            replacement_agreement_id: None,
            amendment_agreement_id: None,
            // Its seller of record publishes the compliance documents its own tax regime
            // requires, so this offer reports them and an offer of a seller that publishes
            // none carries no such member at all.
            seller_compliance_documents: seller_compliance_documents("sp-orion"),
            pricing_model: pricing_model("CONTRACT"),
            // A data subscription: the contract is sized by the data it covers.
            pricing_units: vec![pricing_unit("DATA")],
            visibility_scope: VISIBILITY_PRIVATE.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0004-datafeed-contract".to_string(),
        vec![
            validity_term("t-0004-validity", "P365D", year_ago, month_ago),
            legal_term("t-0004-legal", "StandardDsa"),
        ],
    );

    // ---- l-0004-mlkit ----------------------------------------------------
    let zephyr = seller("sp-zephyr", "Zephyr Labs");
    state.listings.insert(
        "l-0004-mlkit".to_string(),
        Listing {
            listing_id: "l-0004-mlkit".to_string(),
            text: Localized {
                default: text(
                    "Zephyr Vision ML Toolkit",
                    "Pre-trained vision and language models packaged for SageMaker.",
                    "The Zephyr Vision ML Toolkit packages pre-trained image and text models \
                     for SageMaker endpoints and container runtimes.",
                ),
                translations: BTreeMap::new(),
            },
            logo: LogoMedia::of_listing("l-0004-mlkit"),
            integration_guide: Some(catalog_page_path(
                CatalogPageKind::IntegrationGuide,
                "l-0004-mlkit",
            )),
            categories: classified_under(&["machine-learning"]),
            highlights: vec![
                "12 pre-trained models".to_string(),
                "Runs on SageMaker".to_string(),
            ],
            product_ids: vec![
                "p-0004-mlkit-vision".to_string(),
                "p-0005-mlkit-nlp".to_string(),
            ],
            offer_ids: vec!["o-0005-mlkit-usage".to_string()],
            publisher: zephyr.clone(),
            promotional_media: vec![
                promotional_image(
                    "Defect detection",
                    "l-0004-mlkit/defects",
                    "Detected defects on a production line frame.",
                ),
                promotional_video("Toolkit walkthrough", "l-0004-mlkit/walkthrough"),
            ],
            resources: seller_resources(
                "sp-zephyr",
                &contacts("ml@example.com", "+1-206-555-0104"),
                "l-0004-mlkit",
            ),
            seller_engagements: seller_engagements("sp-zephyr", "l-0004-mlkit"),
            use_cases: vec![
                use_case(
                    "document-understanding",
                    "Document understanding",
                    "Extract structure from scanned documents.",
                ),
                use_case(
                    "visual-inspection",
                    "Visual inspection",
                    "Spot defects on a production line from camera frames.",
                ),
            ],
            reviews: reviews("4.9", 240, &[]),
        },
    );
    state.products.insert(
        "p-0004-mlkit-vision".to_string(),
        Product {
            product_id: "p-0004-mlkit-vision".to_string(),
            listing_id: "l-0004-mlkit".to_string(),
            text: Localized {
                default: text(
                    "Zephyr Vision Models",
                    "Image classification and detection models for SageMaker.",
                    "Zephyr Vision Models is a family of image classification, detection and \
                     segmentation models deployable to SageMaker endpoints.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: zephyr.clone(),
            logo: LogoMedia::of_listing("l-0004-mlkit"),
            categories: classified_under(&["machine-learning"]),
            highlights: vec!["GPU and CPU variants".to_string()],
            promotional_media: vec![promotional_video(
                "Vision models in SageMaker",
                "p-0004-mlkit-vision/overview",
            )],
            resources: seller_resources(
                "sp-zephyr",
                &contacts("ml@example.com", "+1-206-555-0104"),
                "p-0004-mlkit-vision",
            ),
            seller_engagements: seller_engagements("sp-zephyr", "p-0004-mlkit-vision"),
            fulfillment_options: vec![
                sagemaker_model_option(
                    &issued_fulfillment_option_id("0007-mlkit-vision-model"),
                    "3.1.0",
                    "Deploy the model package to a SageMaker endpoint and post images to it.",
                    &["image/jpeg", "image/png"],
                ),
                sagemaker_algorithm_option(
                    &issued_fulfillment_option_id("0008-mlkit-vision-algorithm"),
                    "3.1.0",
                    "Fine-tune the detector on your own labelled frames with a SageMaker \
                     training job.",
                ),
            ],
        },
    );
    state.products.insert(
        "p-0005-mlkit-nlp".to_string(),
        Product {
            product_id: "p-0005-mlkit-nlp".to_string(),
            listing_id: "l-0004-mlkit".to_string(),
            text: Localized {
                default: text(
                    "Zephyr Language Models",
                    "Text classification and extraction models in a container.",
                    "Zephyr Language Models ships text classification, entity extraction and \
                     summarisation models as an OCI container.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: zephyr.clone(),
            logo: LogoMedia::of_listing("l-0004-mlkit"),
            categories: classified_under(&["machine-learning"]),
            highlights: vec!["Runs on EKS or ECS".to_string()],
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-zephyr",
                &contacts("ml@example.com", "+1-206-555-0104"),
                "p-0005-mlkit-nlp",
            ),
            seller_engagements: seller_engagements("sp-zephyr", "p-0005-mlkit-nlp"),
            fulfillment_options: vec![container_option(
                &issued_fulfillment_option_id("0009-mlkit-nlp-container"),
                "Zephyr Language Models",
                "3.1.0",
                "Pull the image from the registry and run it behind your own ingress.",
            )],
        },
    );
    state.offers.insert(
        "o-0005-mlkit-usage".to_string(),
        Offer {
            offer_id: "o-0005-mlkit-usage".to_string(),
            offer_name: Some("Zephyr Vision ML Toolkit — per request".to_string()),
            name_translations: BTreeMap::new(),
            expiration_time: Some(next_year),
            available_from_time: Some(year_ago),
            seller_of_record: zephyr,
            product_ids: vec![
                "p-0004-mlkit-vision".to_string(),
                "p-0005-mlkit-nlp".to_string(),
            ],
            offer_set_id: None,
            agreement_proposal_id: agreement_proposal_id(5, "mlkit-usage"),
            replacement_agreement_id: None,
            amendment_agreement_id: None,
            seller_compliance_documents: seller_compliance_documents("sp-zephyr"),
            pricing_model: pricing_model("USAGE"),
            // The dimension its rate card meters: inference requests.
            pricing_units: vec![pricing_unit("REQUESTS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0005-mlkit-usage".to_string(),
        vec![
            validity_term("t-0005-validity", "P365D", year_ago, next_year),
            usage_based_term("t-0005-usage", "Inference", "Inference request", "Requests", "0.002"),
            support_term("t-0005-support", "No refunds on consumed inference."),
        ],
    );

    // ---- l-0005-devtools -------------------------------------------------
    let helios = seller("sp-helios", "Helios Tools");
    state.listings.insert(
        "l-0005-devtools".to_string(),
        Listing {
            listing_id: "l-0005-devtools".to_string(),
            text: Localized {
                default: text(
                    "Helios DevOps Toolchain",
                    "Build, release and policy tooling for container platforms.",
                    "The Helios DevOps Toolchain bundles build caching, release promotion and \
                     policy checks for Kubernetes platforms, installed with Helm.",
                ),
                translations: BTreeMap::new(),
            },
            logo: LogoMedia::of_listing("l-0005-devtools"),
            integration_guide: None,
            categories: classified_under(&["devops"]),
            highlights: vec!["Works with the licences you already own".to_string()],
            product_ids: vec!["p-0006-devtools-pipeline".to_string()],
            offer_ids: vec!["o-0006-devtools-byol".to_string()],
            publisher: helios.clone(),
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-helios",
                &contacts("dev@example.com", "+1-206-555-0105"),
                "l-0005-devtools",
            ),
            seller_engagements: seller_engagements("sp-helios", "l-0005-devtools"),
            use_cases: vec![use_case(
                "release-automation",
                "Release automation",
                "Promote builds between environments with policy gates.",
            )],
            reviews: reviews("4.3", 77, &[("PEERSPOT", "4.7", 25)]),
        },
    );
    state.products.insert(
        "p-0006-devtools-pipeline".to_string(),
        Product {
            product_id: "p-0006-devtools-pipeline".to_string(),
            listing_id: "l-0005-devtools".to_string(),
            text: Localized {
                default: text(
                    "Helios Pipeline Server",
                    "The Helios build and release server, as a Helm chart.",
                    "Helios Pipeline Server runs build and release pipelines inside your own \
                     Kubernetes cluster.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: helios.clone(),
            logo: LogoMedia::of_listing("l-0005-devtools"),
            categories: classified_under(&["devops"]),
            highlights: vec!["Self hosted".to_string()],
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-helios",
                &contacts("dev@example.com", "+1-206-555-0105"),
                "p-0006-devtools-pipeline",
            ),
            seller_engagements: seller_engagements("sp-helios", "p-0006-devtools-pipeline"),
            fulfillment_options: vec![
                helm_option(
                    &issued_fulfillment_option_id("0010-devtools-helm"),
                    "Helios Pipeline Server",
                    "2.4.0",
                    "helm install helios oci://example.com/charts/helios-pipeline --version \
                     2.4.0",
                ),
                container_option(
                    &issued_fulfillment_option_id("0011-devtools-container"),
                    "Helios Pipeline Server",
                    "2.4.0",
                    "Run the image directly when you do not install with Helm.",
                ),
                eks_add_on_option(
                    &issued_fulfillment_option_id("0012-devtools-eks-add-on"),
                    "Helios policy gate",
                    "2.4.0",
                    "Enable the add-on on the cluster that runs your pipelines.",
                ),
            ],
        },
    );
    state.offers.insert(
        "o-0006-devtools-byol".to_string(),
        Offer {
            offer_id: "o-0006-devtools-byol".to_string(),
            offer_name: Some("Helios DevOps Toolchain — BYOL".to_string()),
            name_translations: BTreeMap::new(),
            expiration_time: None,
            available_from_time: Some(year_ago),
            seller_of_record: helios,
            product_ids: vec!["p-0006-devtools-pipeline".to_string()],
            offer_set_id: None,
            agreement_proposal_id: agreement_proposal_id(6, "devtools-byol"),
            replacement_agreement_id: None,
            amendment_agreement_id: None,
            seller_compliance_documents: seller_compliance_documents("sp-helios"),
            pricing_model: pricing_model("BYOL"),
            // The buyer brings licences it already owns, counted in units of them.
            pricing_units: vec![pricing_unit("UNITS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0006-devtools-byol".to_string(),
        vec![legal_term("t-0006-legal", "CustomEula")],
    );

    // ---- l-0006-backup ---------------------------------------------------
    let vertex = seller("sp-vertex", "Vertex Storage");
    state.listings.insert(
        "l-0006-backup".to_string(),
        Listing {
            listing_id: "l-0006-backup".to_string(),
            text: Localized {
                default: text(
                    "Vertex Backup Analytics",
                    "Reporting and anomaly detection over backup estates.",
                    "Vertex Backup Analytics reports on backup coverage, restore readiness and \
                     anomalous change rates across an estate.",
                ),
                translations: BTreeMap::new(),
            },
            logo: LogoMedia::of_listing("l-0006-backup"),
            integration_guide: None,
            categories: classified_under(&["storage"]),
            highlights: vec!["Coverage reporting".to_string()],
            product_ids: vec!["p-0007-backup-agent".to_string()],
            offer_ids: vec!["o-0007-backup-contract".to_string()],
            publisher: vertex.clone(),
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-vertex",
                &contacts("backup@example.com", "+1-206-555-0106"),
                "l-0006-backup",
            ),
            seller_engagements: seller_engagements("sp-vertex", "l-0006-backup"),
            use_cases: vec![use_case(
                "backup-reporting",
                "Backup reporting",
                "Report on backup coverage and restore readiness.",
            )],
            reviews: reviews("4.0", 33, &[]),
        },
    );
    state.products.insert(
        "p-0007-backup-agent".to_string(),
        Product {
            product_id: "p-0007-backup-agent".to_string(),
            listing_id: "l-0006-backup".to_string(),
            text: Localized {
                default: text(
                    "Vertex Backup Collector",
                    "The hosted collector behind Vertex Backup Analytics.",
                    "The Vertex Backup Collector reads backup inventories and feeds the Vertex \
                     Backup Analytics reports.",
                ),
                translations: BTreeMap::new(),
            },
            manufacturer: vertex.clone(),
            logo: LogoMedia::of_listing("l-0006-backup"),
            categories: classified_under(&["storage"]),
            highlights: vec!["Read-only access".to_string()],
            promotional_media: Vec::new(),
            resources: seller_resources(
                "sp-vertex",
                &contacts("backup@example.com", "+1-206-555-0106"),
                "p-0007-backup-agent",
            ),
            seller_engagements: seller_engagements("sp-vertex", "p-0007-backup-agent"),
            fulfillment_options: vec![
                saas_option(
                    &issued_fulfillment_option_id("0013-backup-saas"),
                    SaasServedPages {
                        registration: true,
                        launch: true,
                    },
                    "DISABLED",
                    Some(
                        "Grant the collector read-only access to your backup inventories, \
                         then open the Vertex console.",
                    ),
                    available_for_fulfillment_since(7),
                ),
                professional_services_option(&issued_fulfillment_option_id("0014-backup-onboarding")),
            ],
        },
    );
    state.offers.insert(
        "o-0007-backup-contract".to_string(),
        Offer {
            offer_id: "o-0007-backup-contract".to_string(),
            offer_name: Some("Vertex Backup Analytics — annual".to_string()),
            name_translations: BTreeMap::new(),
            expiration_time: Some(next_year),
            available_from_time: Some(month_ago),
            seller_of_record: vertex,
            product_ids: vec!["p-0007-backup-agent".to_string()],
            offer_set_id: None,
            agreement_proposal_id: agreement_proposal_id(7, "backup-contract"),
            replacement_agreement_id: None,
            // The catalog's AMENDMENT purchase option: an offer the seller extended an
            // existing agreement with, which is the agreement this offer would amend.
            amendment_agreement_id: Some("ag-0007-backup-initial".to_string()),
            seller_compliance_documents: seller_compliance_documents("sp-vertex"),
            pricing_model: pricing_model("CONTRACT"),
            // The dimension its free-trial grant and recurring payment are counted in:
            // protected tiers.
            pricing_units: vec![pricing_unit("TIERS")],
            visibility_scope: VISIBILITY_PUBLIC.to_string(),
        },
    );
    state.offer_terms.insert(
        "o-0007-backup-contract".to_string(),
        vec![
            validity_term("t-0007-validity", "P365D", month_ago, next_year),
            free_trial_term(
                "t-0007-free-trial",
                "P30D",
                "ProtectedTier",
                "Protected tier",
                "Tiers",
            ),
            recurring_payment_term("t-0007-recurring", "450.00"),
            // Renews for as long as the buyer keeps it: a renewal term with no
            // `maxRenewals` is "unlimited renewals".
            renewal_term("t-0007-renewal", None),
        ],
    );

    seed_breadth(&mut state, now);
    taxonomy_rows::seed_taxonomy_rows(&mut state, now);
    // Last, because a principal offer's discount term names the products it applies to and
    // reads them off the records seeded above.
    principal_offers::seed_principal_offers(&mut state, now);

    state
}

// ---------------------------------------------------------------------------
// The catalog's breadth: the listings that make paging, the whole fulfillment
// union and the category taxonomy reachable.
// ---------------------------------------------------------------------------

/// The sellers the breadth rows are published by, taken in turn.
const BREADTH_SELLERS: &[(&str, &str)] = &[
    ("sp-aurora", "Aurora Systems"),
    ("sp-borealis", "Borealis Data"),
    ("sp-cirrus", "Cirrus Security"),
    ("sp-delta-labs", "Delta Labs"),
    ("sp-equinox", "Equinox Industrial"),
];

/// Every pricing model with the name the catalog displays it by, which is what
/// `PricingModel$displayName` ("The human-readable name of the pricing model") carries.
///
/// Source: the `PricingModelType` enum
/// (`smithy_query(query="shape",shape="PricingModelType")`), generated as
/// `PRICING_MODEL_TYPE_VALUES`, paired with AWS Marketplace's own label for each value.
pub const PRICING_MODEL_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("USAGE", "Usage based"),
    ("CONTRACT", "Contract"),
    ("BYOL", "Bring your own license"),
    ("FREE", "Free"),
];

/// Every pricing unit with the name the catalog displays it by, which is what
/// `PricingUnit$displayName` ("The human-readable name of the pricing unit") carries.
///
/// Source: the `PricingUnitType` enum
/// (`smithy_query(query="shape",shape="PricingUnitType")`), generated as
/// `PRICING_UNIT_TYPE_VALUES`.
pub const PRICING_UNIT_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("USERS", "Users"),
    ("HOSTS", "Hosts"),
    ("BANDWIDTH", "Bandwidth"),
    ("DATA", "Data"),
    ("TIERS", "Tiers"),
    ("REQUESTS", "Requests"),
    ("UNITS", "Units"),
];

/// The name the catalog displays the pricing model `model_type` by, or the type itself when
/// the model grows a value the table above does not name yet — which keeps
/// `PricingModel$displayName` (required, non-blank) satisfiable for it.
pub fn pricing_model_display_name(model_type: &str) -> String {
    PRICING_MODEL_DISPLAY_NAMES
        .iter()
        .find(|(value, _)| *value == model_type)
        .map_or_else(|| model_type.to_string(), |(_, name)| (*name).to_string())
}

/// The name the catalog displays the pricing unit `unit_type` by, or the type itself when the
/// model grows a value the table above does not name yet.
pub fn pricing_unit_display_name(unit_type: &str) -> String {
    PRICING_UNIT_DISPLAY_NAMES
        .iter()
        .find(|(value, _)| *value == unit_type)
        .map_or_else(|| unit_type.to_string(), |(_, name)| (*name).to_string())
}

/// One review record a seeded row carries: what the catalog's review source holds for its
/// listing.
///
/// A row of a derived tier takes one of [`BREADTH_REVIEWS`] in turn, so this type is what a
/// tier states about a row's reviews and [`seed_rows`] is the one place that turns it into a
/// stored [`ReviewSummary`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReviewSeed {
    /// `ReviewSourceSummary$averageRating`.
    pub average_rating: &'static str,
    /// `ReviewSourceSummary$totalReviews`: how many reviews of the row's listing the source
    /// holds, which is what the listing-level standing a search ranks ties by is summed from
    /// ([`total_customer_reviews`]).
    pub total_reviews: i64,
    /// The OTHER sources of [`REVIEW_SOURCES`] that report about the row's listing, each as
    /// `(sourceId, averageRating, totalReviews)`: a listing's reviews are aggregated from
    /// several sources ("Review summaries from different sources, such as AWS Marketplace, G2,
    /// and PeerSpot"), each averaging the reviews IT holds, so every source states a rating of
    /// its own.
    pub also_reported_by: &'static [(&'static str, &'static str, i64)],
}

/// What the review sources hold for a listing NOBODY HAS REVIEWED YET: the marketplace's own
/// source reports zero reviews of it, and no outside source reports about it at all.
///
/// A catalog holds such listings — a record published too recently for a buyer to have
/// reviewed it — so a client reading a page of the catalog meets a summary reporting reviews
/// beside one reporting none, and the rating and count it branches on are the record's own
/// either way.
pub(crate) const UNREVIEWED: ReviewSeed = ReviewSeed {
    average_rating: "0.0",
    total_reviews: 0,
    also_reported_by: &[],
};

/// The review summaries the derived rows carry, taken in turn. They span the whole 0.0–5.0
/// rating range the `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters bound, so a rating filter and
/// the `AVERAGE_CUSTOMER_RATING` facet select some listings and not others, and they span the
/// source mixes a catalog holds — the marketplace's own source alone, with one outside source
/// beside it, with two, and with one that holds none of this listing's reviews — so a client
/// reading a result page meets both an entry that announces where its reviews are read and one
/// that announces nothing.
///
/// Each source of a row states its own rating, and the rows span how those ratings relate: an
/// outside source rating the listing BELOW the marketplace's own source, one rating it ABOVE,
/// one of each on the same listing, and sources that agree — so the listing-level
/// review-count-weighted rating ([`average_customer_rating`]) is a genuine aggregate across
/// sources on some rows and one source's value on others.
const BREADTH_REVIEWS: &[ReviewSeed] = &[
    ReviewSeed {
        average_rating: "4.8",
        total_reviews: 310,
        also_reported_by: &[("G2", "4.6", 118)],
    },
    ReviewSeed {
        average_rating: "4.5",
        total_reviews: 164,
        also_reported_by: &[],
    },
    ReviewSeed {
        average_rating: "4.1",
        total_reviews: 88,
        also_reported_by: &[("PEERSPOT", "4.4", 24)],
    },
    ReviewSeed {
        average_rating: "3.7",
        total_reviews: 42,
        also_reported_by: &[("G2", "4.2", 17), ("PEERSPOT", "3.1", 9)],
    },
    ReviewSeed {
        average_rating: "3.2",
        total_reviews: 19,
        also_reported_by: &[("G2", "0.0", 0)],
    },
    ReviewSeed {
        average_rating: "2.6",
        total_reviews: 11,
        also_reported_by: &[],
    },
    ReviewSeed {
        average_rating: "4.9",
        total_reviews: 7,
        also_reported_by: &[("PEERSPOT", "4.9", 3)],
    },
];

/// The part of the catalog's own KEY for a fulfillment option that names the route it
/// delivers: the type in lower case with its underscores as hyphens, so two options of one
/// product are keyed apart (`…-container`, `…-helm`, `…-eks-add-on`).
///
/// The key is the input of the identifier the catalog issues for the option
/// ([`issued_fulfillment_option_id`]) and never reaches the wire: the identifier a client
/// reads carries neither this nor the product's slug.
fn option_id_part(option_type: &str) -> String {
    option_type.to_lowercase().replace('_', "-")
}

/// A fulfillment option of `option_type` for a breadth row's product.
///
/// One arm per `FulfillmentOptionType`, each building the `FulfillmentOption` UNION MEMBER
/// that type belongs to, so a client that reads a product's fulfillment option type and
/// then deserialises that type's variant finds it.
fn fulfillment_option_for_type(
    option_type: &str,
    id: &str,
    name: &str,
    slug: &str,
    available_from: i64,
) -> FulfillmentOptionRecord {
    match option_type {
        // A derived row's record names the seller's registration landing page and no launch
        // page, so it claims no quick-launch deployment: `quickLaunch` ("Specifies whether
        // the SaaS product supports quick-launch deployment") is an attribute of the
        // product, claimed only where the record states it, and `launchUrl` is the page such
        // a launch sends the buyer to. The row seeds no seller-authored usage text either,
        // so the option carries no `usageInstructions`: an optional member is emitted only
        // where the record holds a value for it.
        "SAAS" => saas_option(
            id,
            SaasServedPages {
                registration: true,
                launch: false,
            },
            "DISABLED",
            None,
            available_from,
        ),
        "API" => api_option(
            id,
            &format!("Call the {name} API with the key issued at registration."),
            vec![aws_service(
                "APIGATEWAY",
                "Amazon API Gateway",
                &format!("Fronts the {name} API."),
            )],
            available_from,
            // A generated row's API option is registered for and called with the key that
            // registration issues; it transacts under no payment protocol and supports no
            // quick launch, so it claims neither.
            ApiAccess {
                api_type: "OTHER",
                quick_launch: "DISABLED",
                payment_protocols: &[],
            },
        ),
        "AMAZON_MACHINE_IMAGE" => ami_option(
            id,
            name,
            "1.0.0",
            "x86_64",
            &format!("Launch the {name} image into a private subnet."),
            "m6i.large",
            available_from,
        ),
        "CLOUDFORMATION_TEMPLATE" => cloudformation_option(
            id,
            name,
            "1.0.0",
            &format!("Create the {name} stack from the template."),
            &format!("{name}, as an AWS CloudFormation template."),
            available_from,
        ),
        "CONTAINER" => container_option(
            id,
            name,
            "1.0.0",
            &format!("Run the {name} image on Amazon ECS or Amazon EKS."),
        ),
        "HELM" => helm_option(
            id,
            name,
            "1.0.0",
            &format!("helm install {slug} oci://example.com/charts/{slug} --version 1.0.0"),
        ),
        "EKS_ADD_ON" => eks_add_on_option(
            id,
            name,
            "1.0.0",
            &format!("Enable the {name} add-on on your cluster."),
        ),
        "EC2_IMAGE_BUILDER_COMPONENT" => ec2_image_builder_option(
            id,
            name,
            "1.0.0",
            &format!("Add the {name} component to an Image Builder recipe."),
        ),
        "DATA_EXCHANGE" => data_exchange_option(
            id,
            &format!("arn:aws:dataexchange:us-east-1::data-sets/{slug}"),
            &format!("The {name} data set."),
        ),
        "SAGEMAKER_ALGORITHM" => sagemaker_algorithm_option(
            id,
            "1.0.0",
            &format!("Train {name} from an Amazon SageMaker notebook."),
        ),
        "SAGEMAKER_MODEL" => sagemaker_model_option(
            id,
            "1.0.0",
            &format!("Deploy {name} to an Amazon SageMaker endpoint."),
            &["application/json", "image/png"],
        ),
        "PROFESSIONAL_SERVICES" => professional_services_option(id),
        "RTB_MODULE" => rtb_module_option(
            id,
            &format!("Attach the {name} module to your AWS RTB Fabric links."),
        ),
        "ECR_PUBLIC" => ecr_public_option(
            id,
            &format!("docker pull public.ecr.aws/{slug}/{slug}:1.0.0"),
        ),
        "DATA_AS_A_SERVICE" => data_as_a_service_option(
            id,
            &format!("Name the recipients of the {name} delivery after you subscribe."),
        ),
        "AWS_VPC_SSE_CONNECT" => aws_vpc_sse_connect_option(
            id,
            &format!("Connect your VPC to the {name} service edge, then route egress to it."),
        ),
        // A `FulfillmentOptionType` the model GAINS later has no builder here, and seeding
        // it as another type's union member would make the catalog claim a fulfillment the
        // row does not have — so it fails loudly at seed time instead.
        other => unreachable!(
            "fulfillment option type {other} has no seed builder; add an arm for its \
             FulfillmentOption union member"
        ),
    }
}

/// Seed one listing, product, offer and set of offer terms per [`BREADTH_ROWS`] row.
///
/// Ids are built from the row's slug in their own `0101..` numeric block, so no generated id
/// can collide with the hand-written records above, and the whole block is derived from the
/// row rather than written out: what each row varies is what the catalog needs to span.
fn seed_breadth(state: &mut ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState, now: i64) {
    // A telephone number per row in the `555-01xx` range reserved for fictional use, clear
    // of the numbers the hand-written records above take, so the `PHONE_NUMBER` resource of
    // two rows is never the same number.
    let phones: Vec<String> = (0..BREADTH_ROWS.len())
        .map(|index| format!("+1-206-555-{:04}", 110 + index))
        .collect();
    let rows: Vec<CatalogRow<'_>> = BREADTH_ROWS
        .iter()
        .enumerate()
        .map(|(index, row)| CatalogRow {
            // Ids in the `0101..` block, clear of the hand-written records above.
            sequence: 101 + index,
            slug: row.slug,
            name: row.name,
            short_description: row.short_description,
            long_description: row.long_description,
            use_cases: row.use_cases,
            promotional_media: row.promotional_media,
            categories: row.categories,
            fulfillment: row.fulfillment,
            highlights: row.highlights,
            seller: BREADTH_SELLERS[index % BREADTH_SELLERS.len()],
            // The pricing the ROW states: how that kind of record is sold and what its
            // pricing is metered in, rather than a rotation of the model's enums by the
            // row's position in this table.
            pricing_model: row.pricing_model,
            pricing_unit: row.pricing_unit,
            reviews: BREADTH_REVIEWS[index % BREADTH_REVIEWS.len()],
            support_phone: &phones[index],
            // Every third row's offer belongs to an offer set, so `OFFERSET` purchase
            // options are reachable for products across the catalog and not only for the
            // one hand-written set above.
            offer_set: index % 3 == 2,
        })
        .collect();
    seed_rows(state, now, &rows);
}

/// One row the seeder derives a whole record block from: a single-product listing with its
/// product, offer, offer terms and — when `offer_set` says so — its offer set.
///
/// Every tier of the seeded catalog ([`BREADTH_ROWS`] and the per-category tier in
/// [`taxonomy_rows`]) describes its rows this way, so one seeding path builds them all and
/// no tier can drift into records shaped differently from another's.
pub(crate) struct CatalogRow<'a> {
    /// The numeric block this row's ids are built in; unique across the whole catalog.
    pub sequence: usize,
    /// The slug every id of this row's records carries after its sequence number.
    pub slug: &'a str,
    pub name: &'a str,
    pub short_description: &'a str,
    /// The record's own detailed description, in paragraph format.
    ///
    /// Stated by the row rather than composed here: `longDescription` is content of the
    /// record, so it restates no other member of it (the categories it is classified under,
    /// the route it is fulfilled through) and a client reading the detail view is shown the
    /// record's prose.
    pub long_description: &'a str,
    /// The use cases the record states, and none for a record that states none.
    pub use_cases: &'a [UseCaseSeed<'a>],
    /// The promotional images the record carries, captioned by the creator of the product
    /// rather than from the record's other members.
    pub promotional_media: &'a [PromotionalImageSeed<'a>],
    /// The taxonomy categories the listing is classified under; each one's ancestors come
    /// with it through [`classified_under`].
    pub categories: &'a [&'a str],
    /// The `FulfillmentOptionType`s its single product is fulfilled through: the options
    /// the record offers.
    pub fulfillment: &'a [&'a str],
    /// The key features the record offers customers, which both its listing and its product
    /// report as `highlights` ("A list of key features that the listing offers to
    /// customers", `HighlightList` @length ..10).
    pub highlights: &'a [&'a str],
    /// The seller it is published by, as `(sellerProfileId, displayName)`.
    pub seller: (&'a str, &'a str),
    /// The `PricingModelType` its offer is sold under.
    pub pricing_model: &'a str,
    /// The `PricingUnitType` its offer's pricing is expressed in.
    pub pricing_unit: &'a str,
    /// What the catalog's review source holds for its listing.
    pub reviews: ReviewSeed,
    /// Its fictional support telephone number.
    pub support_phone: &'a str,
    /// Whether its offer belongs to an offer set.
    pub offer_set: bool,
}

/// Seed one listing, product, offer, set of offer terms and optional offer set per row.
fn seed_rows(
    state: &mut ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState,
    now: i64,
    rows: &[CatalogRow<'_>],
) {
    let month_ago = now - 30 * DAY;
    let next_year = now + 365 * DAY;

    for row in rows {
        let sequence = row.sequence;
        let slug = row.slug;
        let listing_id = format!("l-{sequence:04}-{slug}");
        let product_id = format!("p-{sequence:04}-{slug}");
        let offer_id = format!("o-{sequence:04}-{slug}");
        // The fulfillment option types this row's product is offered through — the ones
        // the record itself names — each with an id of its own, so `ListFulfillmentOptions`
        // pages over several options of one product wherever the record offers several, the
        // way the modelled one-to-many relation allows.
        let option_types = row.fulfillment;
        // A row that names no route would seed a product nothing can be fulfilled through,
        // so it fails here rather than storing a blank record.
        assert!(
            !option_types.is_empty(),
            "a catalog row names the route its product is fulfilled through"
        );

        let (seller_profile_id, seller_name) = row.seller;
        let publisher = seller(seller_profile_id, seller_name);
        let model_type = row.pricing_model;
        let unit_type = row.pricing_unit;
        let unit_name = pricing_unit_display_name(unit_type);

        let categories = classified_under(row.categories);
        // The key features the record offers customers, which its listing and its single
        // product both report: a feature is something the product DOES, so neither is a
        // sentence restating how the record is classified or delivered, and the product's
        // list is not a shortened copy of the listing's.
        let highlights: Vec<String> = row
            .highlights
            .iter()
            .map(|feature| (*feature).to_string())
            .collect();
        // The record's detailed description is the row's OWN prose, stored as stated. A
        // record's prose is content of the record, so none of it is composed here from the
        // record's other members — its short description, its key features, the categories it
        // is classified under or the route it is fulfilled through — each of which the
        // response already carries in a member of its own.
        let listing_text = Localized {
            default: text(row.name, row.short_description, row.long_description),
            translations: BTreeMap::new(),
        };
        let logo = LogoMedia::of_listing(&listing_id);
        let support_email = format!("support@{slug}.example.com");
        // The row's own number in the `555-01xx` range reserved for fictional use, so the
        // `PHONE_NUMBER` resource of two rows is never the same number.
        let support_phone = row.support_phone;

        // Neither a badge nor the listing's pricing is seeded: `listing_badges`,
        // `listing_pricing_models` and `listing_pricing_units` derive each from the records
        // the listing restates, so this row's deployment status and its offer's pricing
        // decide them.

        state.listings.insert(
            listing_id.clone(),
            Listing {
                listing_id: listing_id.clone(),
                text: listing_text.clone(),
                logo: logo.clone(),
                integration_guide: None,
                categories: categories.clone(),
                highlights: highlights.clone(),
                product_ids: vec![product_id.clone()],
                offer_ids: vec![offer_id.clone()],
                publisher: publisher.clone(),
                // The promotional media the record carries: the images the row states, and
                // none at all for a record whose creator publishes no promotional media
                // ([`publishes_promotional_media`]) — the required list is then empty rather
                // than carrying an image the record does not have.
                promotional_media: match publishes_promotional_media(seller_profile_id) {
                    false => Vec::new(),
                    true => row
                        .promotional_media
                        .iter()
                        .enumerate()
                        .map(|(index, image)| {
                            promotional_image(
                                image.title,
                                &format!("{listing_id}/{}", index + 1),
                                image.description,
                            )
                        })
                        .collect(),
                },
                resources: seller_resources(
                    seller_profile_id,
                    &contacts(&support_email, support_phone),
                    &listing_id,
                ),
                seller_engagements: seller_engagements(seller_profile_id, &listing_id),
                // The use cases the record states, each as stated: `UseCase$description`
                // describes a scenario the product applies to, so it is the record's own
                // prose rather than its short description with a feature appended — and a
                // record that states none carries the empty list.
                use_cases: row
                    .use_cases
                    .iter()
                    .map(|seed| use_case(seed.value, seed.display_name, seed.description))
                    .collect(),
                reviews: reviews(
                    row.reviews.average_rating,
                    row.reviews.total_reviews,
                    row.reviews.also_reported_by,
                ),
            },
        );

        state.products.insert(
            product_id.clone(),
            Product {
                product_id: product_id.clone(),
                listing_id: listing_id.clone(),
                text: listing_text,
                manufacturer: publisher.clone(),
                logo,
                categories,
                // The product's own key features, which for a single-product listing are
                // the features that listing offers: one record, one set of features, and
                // neither view shortens the other's.
                highlights,
                promotional_media: Vec::new(),
                resources: seller_resources(
                    seller_profile_id,
                    &contacts(&support_email, support_phone),
                    &product_id,
                ),
                seller_engagements: seller_engagements(seller_profile_id, &product_id),
                fulfillment_options: option_types
                    .iter()
                    .map(|option_type| {
                        fulfillment_option_for_type(
                            option_type,
                            &issued_fulfillment_option_id(&format!(
                                "{sequence:04}-{slug}-{}",
                                option_id_part(option_type)
                            )),
                            row.name,
                            slug,
                            available_for_fulfillment_since(sequence),
                        )
                    })
                    .collect(),
            },
        );

        // The row says whether its offer belongs to an offer set, so `OFFERSET` purchase
        // options are reachable for products across the catalog and not only for the one
        // hand-written set above.
        let offer_set_id = row.offer_set.then(|| format!("os-{sequence:04}-{slug}"));
        state.offers.insert(
            offer_id.clone(),
            Offer {
                offer_id: offer_id.clone(),
                offer_name: Some(format!(
                    "{} — {}",
                    row.name,
                    pricing_model_display_name(model_type)
                )),
                name_translations: BTreeMap::new(),
                expiration_time: Some(next_year),
                available_from_time: Some(month_ago),
                seller_of_record: publisher.clone(),
                product_ids: vec![product_id],
                offer_set_id: offer_set_id.clone(),
                agreement_proposal_id: agreement_proposal_id(sequence, slug),
                replacement_agreement_id: None,
                amendment_agreement_id: None,
                // The documents this row's seller of record publishes, which is what an
                // offer reports: a seller that publishes none gives its offers no such
                // member at all.
                seller_compliance_documents: seller_compliance_documents(seller_profile_id),
                pricing_model: pricing_model(model_type),
                // The dimension this offer's pricing is expressed in, which the listing it
                // belongs to restates as its `pricingUnits`.
                pricing_units: vec![pricing_unit(unit_type)],
                visibility_scope: VISIBILITY_PUBLIC.to_string(),
            },
        );

        let mut terms = vec![validity_term(
            &format!("t-{sequence:04}-validity"),
            "P365D",
            month_ago,
            next_year,
        )];
        match model_type {
            "USAGE" => terms.push(usage_based_term(
                &format!("t-{sequence:04}-usage"),
                unit_type,
                &unit_name,
                &unit_name,
                "0.05",
            )),
            "CONTRACT" => {
                terms.push(recurring_payment_term(
                    &format!("t-{sequence:04}-recurring"),
                    "900.00",
                ));
                // A contract renews at the end of each agreement period, which is what
                // this offer's AUTO_RENEW badge restates.
                terms.push(renewal_term(&format!("t-{sequence:04}-renewal"), Some(2)));
            }
            // BYOL and FREE carry no payment term: the buyer pays the seller directly, or
            // nothing at all.
            _ => {}
        }
        terms.push(legal_term(&format!("t-{sequence:04}-legal"), "StandardEula"));
        state.offer_terms.insert(offer_id.clone(), terms);

        if let Some(offer_set_id) = offer_set_id {
            state.offer_sets.insert(
                offer_set_id.clone(),
                OfferSet {
                    offer_set_id,
                    offer_set_name: Some(format!("{} purchase options", row.name)),
                    available_from_time: Some(month_ago),
                    expiration_time: Some(next_year),
                    buyer_notes: None,
                    seller_of_record: publisher,
                    offer_ids: vec![offer_id],
                    visibility_scope: VISIBILITY_PUBLIC.to_string(),
                },
            );
        }
    }
}
