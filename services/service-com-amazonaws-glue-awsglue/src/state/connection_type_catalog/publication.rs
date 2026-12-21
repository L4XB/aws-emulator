// SPDX-License-Identifier: CC0-1.0

//! The DISPLAY NAME the catalog publishes for one connection type, beside the way it is
//! reached, with the DESCRIPTION it publishes and the LOGO ASSET it resolves to.
//!
//! It is the type's own data, like the data source its entry names: the listing of the
//! connection types binds it as `ConnectionTypeBrief$DisplayName` ("the human-readable name
//! for the connection type that is displayed in the Glue console"), and a read of ONE type
//! reports the same name beside the descriptors of its properties. It cannot be derived from
//! the way a source is reached — two stores reached over JDBC are published under their own
//! product names — so it is recorded here, one row per type the service ships, keyed by that
//! type.
//!
//! A row is the published data of the connector, not prose about it: the display name is the
//! product as its vendor writes it, the description is the vendor's own account of that
//! product, and the logo is the published asset of the type where the catalog holds one and
//! the shared default asset where it does not. A type with no row of its own is displayed
//! under its own name, and the catalog holds a display-name row for every type it serves,
//! which this crate's tests keep true.
//!
//! WHICH types the catalog publishes a listing entry of their own for is published data too
//! ([`connection_type_published_under`]): the modelled enum a create names a type from is the
//! wider set, so a type whose product the catalog publishes under another type is read like
//! any other and listed under none.
//!
//! The VENDOR of a type and the CATEGORIES it is filed under are recorded with the type's own
//! catalog row instead ([`ConnectionTypeEntry`](super::ConnectionTypeEntry)), beside the
//! capabilities published for it: `ConnectionTypeBrief$Vendor` is the vendor id of the
//! connector rather than prose naming the organisation, and which id that is — this service's
//! own for a connector it maintains, the one the connector is published under where its own
//! vendor publishes it — is published per type, as is the category token a client filters the
//! listing by.

/// The human-readable name `connection_type` is displayed under: the row recorded for it, and
/// otherwise the type's own name. The type named is one of the catalog's own
/// ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG)), whose names are the
/// modelled ones.
#[must_use]
pub fn connection_type_display_name(connection_type: &'static str) -> &'static str {
    CONNECTION_TYPE_DISPLAY_NAMES
        .iter()
        .find_map(|(declared, display_name)| (*declared == connection_type).then_some(*display_name))
        .unwrap_or(connection_type)
}

/// The DESCRIPTION the catalog publishes for `connection_type`, or `None` for a type whose
/// published text this catalog does not hold.
///
/// `ConnectionTypeBrief$Description` is published CATALOG DATA, not prose composed about the
/// type: it is the vendor's own account of the product a connection of the type reaches, so a
/// console that renders the connection-type picker shows the same sentence the service
/// serves. It therefore cannot be derived from the way a source is reached — two SaaS sources
/// read over REST are described by their own vendors in their own words — and is recorded
/// here, one row per type the published text is held for ([`CONNECTION_TYPE_DESCRIPTIONS`]).
/// A type with no row of its own is described by the catalog's own entry line over the name it
/// is displayed under ([`catalog_entry_description`]).
#[must_use]
pub fn connection_type_description(connection_type: &str) -> Option<&'static str> {
    CONNECTION_TYPE_DESCRIPTIONS
        .iter()
        .find_map(|(declared, description)| (*declared == connection_type).then_some(*description))
}

/// The vendor id the catalog publishes for a connection type THIS SERVICE maintains the
/// connector of: the service's own id, because the connector reaching the source is the one it
/// ships rather than one the source's vendor publishes.
///
/// RECORDED catalog data: the listing publishes this id as `ConnectionTypeBrief$Vendor` for a
/// type whose connector the service maintains, and the id the connector is published under for
/// a type whose own vendor publishes it — which of the two a type carries is recorded on that
/// type's own catalog row ([`ConnectionTypeEntry::vendor`](super::ConnectionTypeEntry::vendor)).
pub const CONNECTOR_VENDOR_SELF: &str = "AWS";

/// The catalog's OWN entry for a connection type, naming the product it is displayed as: the
/// one-line entry the catalog publishes as `Description` for a type it holds no text of its own
/// for, where the description is the catalog's own statement of what the type is rather than a
/// vendor's account of a product.
///
/// RECORDED catalog data — fixed text per type, its one variable part the display name recorded
/// for that type ([`connection_type_display_name`]). Source: the
/// `glue-catalog-list-connection-types` listing, whose entries for the types the service
/// maintains carry this entry line.
#[must_use]
pub fn catalog_entry_description(display_name: &str) -> String {
    format!("Connection Type for {display_name}")
}

/// Where the service's own documentation describes what a connection of `connection_type` is
/// configured with, or `None` for a type the catalog publishes no address of its own
/// documentation for.
///
/// RECORDED catalog data: the listing publishes this address for a type whose connector the
/// service maintains and therefore documents — which is what `self_published` says, read off
/// the vendor id of that type's own catalog row — and publishes none for a connector the
/// source's own vendor publishes and documents. It is fixed per type with no request- or
/// state-derived part, so it is composed from the recorded page and anchor and not from the
/// address this emulator is served on: the PAGE a type's documentation lives on where the
/// catalog records one of its own for it ([`CONNECTION_TYPE_DOCUMENTATION_PAGES`]), and
/// otherwise the section of the connection-properties page named for the type, which is the
/// type's own name in lower case.
///
/// It is published as an ABSOLUTE address ([`DOCUMENTATION_ORIGIN`]), as every URL member of a
/// read is: `ConnectionTypeBrief$DocumentationUrl` is a `UrlString` a client dereferences, and
/// a path alone resolves against whatever origin the client happens to hold, which is not where
/// the documentation is published.
#[must_use]
pub fn connection_type_documentation_url(
    connection_type: &str,
    self_published: bool,
) -> Option<String> {
    if !self_published {
        return None;
    }
    if let Some(page) = CONNECTION_TYPE_DOCUMENTATION_PAGES
        .iter()
        .find_map(|(declared, page)| (*declared == connection_type).then_some(*page))
    {
        return Some(format!("{DOCUMENTATION_ORIGIN}{page}"));
    }
    Some(connection_properties_section_url(connection_type))
}

/// The section of the service's own connection-properties documentation that describes what a
/// connection of `connection_type` is configured with: the page the catalog documents the
/// configuration of every type on, and the section of it named for the type, which is the
/// type's own name in lower case.
///
/// The one place that composition lives, so the address a LISTING publishes for the type
/// ([`connection_type_documentation_url`]) and the address a PROPERTY of that type is
/// documented at (`crate::state::PropertySpec::documented`) cannot name different pages.
#[must_use]
pub fn connection_properties_section_url(connection_type: &str) -> String {
    format!(
        "{DOCUMENTATION_ORIGIN}{CONNECTION_PROPERTIES_PAGE}#connection-properties-{}",
        connection_type.to_ascii_lowercase()
    )
}

/// The origin this service's own documentation is published on, which every published
/// documentation address is absolute against ([`connection_type_documentation_url`]). The pages
/// recorded beside it are the paths ON this origin, so one row states the page and this states
/// where the pages are served from.
pub const DOCUMENTATION_ORIGIN: &str = "https://docs.aws.amazon.com";

/// The page [`connection_type_documentation_url`] names a section of, as a path on
/// [`DOCUMENTATION_ORIGIN`].
const CONNECTION_PROPERTIES_PAGE: &str = "/glue/latest/dg/connection-properties.html";

/// The connection types whose documentation the catalog publishes a PAGE of its own for,
/// rather than a section of the connection-properties page.
///
/// RECORDED catalog data, keyed by the type: a type's documentation address is published per
/// type, so a type the catalog documents on a page of its own carries that page here. Source:
/// the recorded `ListConnectionTypes` page, whose brief for `BIGQUERY` names the page that
/// describes connecting to that source.
///
/// INCOMPLETE for the same reason [`CONNECTION_TYPE_DESCRIPTIONS`] is: a type the corpus does
/// not disclose a page for is published under the section of the connection-properties page
/// named for it, and a row belongs here once a listing shows that type published under a page
/// of its own.
pub const CONNECTION_TYPE_DOCUMENTATION_PAGES: &[(&str, &str)] =
    &[("BIGQUERY", "/glue/latest/dg/connecting-to-data-bigquery.html")];

/// The published description of each connection type the catalog holds one for: the type,
/// then the vendor's own account of the product, as the service publishes it.
///
/// RECORDED catalog data — fixed text per type, with no request- or state-derived part — so
/// the rows are the published sentences themselves and not a template over them. Source: the
/// `glue-catalog-list-connection-types` listing, whose entries carry the published
/// `Description` of each type.
///
/// A row is needed only for a type the catalog describes in text of its own, because a type it
/// holds no such text for is described by the catalog's own entry line instead
/// ([`catalog_entry_description`]).
///
/// INCOMPLETE, deliberately: the published text is recorded for the types below and for no
/// other, because the corpus discloses no further published prose. Such a type with no row is
/// described by the catalog's own entry line over the name it is displayed under, which is the
/// other form the recorded catalog publishes — so a row should be added for every type whose
/// published text becomes available, rather than a sentence being written for it.
pub const CONNECTION_TYPE_DESCRIPTIONS: &[(&str, &str)] = &[
    (
        "ADOBEANALYTICS",
        "Adobe Analytics is a business intelligence solution for combining and analyzing data \
         from any digital point in the customer journey.",
    ),
    (
        "ASANA",
        "Asana is a work management platform used by individuals and teams to track tasks and \
         deliverables in one place.",
    ),
    // Recorded: the catalog describes this type in a sentence of its own rather than under its
    // entry line, even though the connector is one this service maintains.
    ("BIGQUERY", "Connect to Google BigQuery."),
    (
        "BLACKBAUD",
        "Blackbaud Raiser's Edge NXT is a comprehensive cloud-based fundraising and donor \
         management software solution built specifically for nonprofits and the entire social \
         good community.",
    ),
    (
        "CIRCLECI",
        "CircleCI is a continuous integration and continuous delivery platform. Your CircleCI \
         account contains data about your projects, pipelines, workflows, and more.",
    ),
];

/// The connection type the catalog publishes the product of `connection_type` under, where
/// that is ANOTHER type — and `None` for a type the catalog publishes a listing entry of its
/// own for, which is nearly every one it serves.
///
/// The modelled `ConnectionType` enum is the key space of `ConnectionInput$ConnectionType`
/// ([`crate::ops::types::CONNECTION_TYPE_VALUES`]) and is WIDER than the published catalog:
/// it also declares a superseded spelling of a product the catalog publishes under another
/// type. The listing publishes one entry per connector the catalog ships, so a type whose
/// product is published under another type is not listed beside it, while a read of that type
/// still answers — it is a type a create admits.
///
/// RECORDED catalog data, keyed by the type: which spellings the catalog publishes an entry of
/// its own for is published by the catalog and not derivable from the names. Source: the
/// recorded `ListConnectionTypes` page, which carries `BLACKBAUD` — published as the vendor's
/// Raiser's Edge product ([`CONNECTION_TYPE_DISPLAY_NAMES`]) — and no entry at all for the
/// NXT spelling of the same product, the next entry in connection-type order being `CIRCLECI`.
/// Two spellings of one product are NOT by themselves one entry: the same page carries both
/// `PIPEDIVE` and `PIPEDRIVE`, so a row belongs here only where a recorded listing shows the
/// type absent.
#[must_use]
pub fn connection_type_published_under(connection_type: &str) -> Option<&'static str> {
    CONNECTION_TYPES_PUBLISHED_UNDER_ANOTHER_TYPE
        .iter()
        .find_map(|(declared, published_as)| (*declared == connection_type).then_some(*published_as))
}

/// Whether the catalog publishes a listing entry OF ITS OWN for `connection_type`, as against
/// a type whose product it publishes under another type
/// ([`connection_type_published_under`]).
#[must_use]
pub fn publishes_own_listing_entry(connection_type: &str) -> bool {
    connection_type_published_under(connection_type).is_none()
}

/// The modelled connection types the catalog publishes no listing entry of their own for:
/// the type, then the type its product is published under. See
/// [`connection_type_published_under`].
pub const CONNECTION_TYPES_PUBLISHED_UNDER_ANOTHER_TYPE: &[(&str, &str)] =
    &[("BLACKBAUDRAISEREDGENXT", "BLACKBAUD")];

/// Whether the catalog publishes a logo asset OF ITS OWN for `connection_type`, as against
/// the shared default one every other type resolves to
/// ([`connection_type_logo_asset`](super::connection_type_logo_asset)).
#[must_use]
pub fn has_own_logo_asset(connection_type: &str) -> bool {
    CONNECTION_TYPES_WITH_THEIR_OWN_LOGO.contains(&connection_type)
}

/// The connection types the catalog publishes a logo asset of their own for.
///
/// RECORDED catalog data: which types have a logo of their own and which share the default
/// one is published per type, so it is recorded here rather than assumed of every type.
/// Source: the `glue-connection-type-catalog` listing (its first ten entries), which resolves
/// `AZURECOSMOS`, `AZURESQL` and `BIGQUERY` to an asset named after the type and every other
/// entry it carries (`ADOBEANALYTICS`, `ASANA`, `BLACKBAUD`, `BLACKBAUDRAISEREDGENXT`,
/// `CIRCLECI`, `CLOUDERAHIVE`, `CLOUDERAIMPALA`) to the shared default asset.
///
/// INCOMPLETE for the same reason [`CONNECTION_TYPE_DESCRIPTIONS`] is: a type the corpus does
/// not cover is published under the shared default asset, which is the answer for a type that
/// has no logo of its own; a row belongs here once a listing shows that type resolving to an
/// asset of its own.
pub const CONNECTION_TYPES_WITH_THEIR_OWN_LOGO: &[&str] = &["AZURECOSMOS", "AZURESQL", "BIGQUERY"];

/// One row per connection type the service serves, in the order the catalog declares them
/// ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG)): the type, then the name it
/// is displayed under.
pub const CONNECTION_TYPE_DISPLAY_NAMES: &[(&str, &str)] = &[
    ("JDBC", "JDBC"),
    ("SFTP", "SFTP"),
    ("MONGODB", "MongoDB"),
    ("KAFKA", "Apache Kafka"),
    ("NETWORK", "Network"),
    ("MARKETPLACE", "AWS Marketplace"),
    ("CUSTOM", "Custom connector"),
    ("SALESFORCE", "Salesforce"),
    ("VIEW_VALIDATION_REDSHIFT", "Amazon Redshift"),
    ("VIEW_VALIDATION_ATHENA", "Amazon Athena"),
    ("GOOGLEADS", "Google Ads"),
    ("GOOGLESHEETS", "Google Sheets"),
    ("GOOGLEANALYTICS4", "Google Analytics 4"),
    ("SERVICENOW", "ServiceNow"),
    ("MARKETO", "Adobe Marketo Engage"),
    ("SAPODATA", "SAP OData"),
    ("ZENDESK", "Zendesk"),
    ("JIRACLOUD", "Jira Cloud"),
    ("NETSUITEERP", "NetSuite ERP"),
    ("HUBSPOT", "HubSpot"),
    ("FACEBOOKADS", "Facebook Ads"),
    ("INSTAGRAMADS", "Instagram Ads"),
    ("ZOHOCRM", "Zoho CRM"),
    ("SALESFORCEPARDOT", "Salesforce Pardot"),
    ("SALESFORCEMARKETINGCLOUD", "Salesforce Marketing Cloud"),
    ("ADOBEANALYTICS", "Adobe Analytics"),
    ("SLACK", "Slack"),
    ("LINKEDIN", "LinkedIn"),
    ("MIXPANEL", "Mixpanel"),
    ("ASANA", "Asana"),
    ("STRIPE", "Stripe"),
    ("SMARTSHEET", "Smartsheet"),
    ("DATADOG", "Datadog"),
    ("WOOCOMMERCE", "WooCommerce"),
    ("INTERCOM", "Intercom"),
    ("SNAPCHATADS", "Snapchat Ads"),
    ("PAYPAL", "PayPal"),
    ("QUICKBOOKS", "QuickBooks"),
    ("FACEBOOKPAGEINSIGHTS", "Facebook Page Insights"),
    ("FRESHDESK", "Freshdesk"),
    ("TWILIO", "Twilio"),
    ("DOCUSIGNMONITOR", "Docusign Monitor"),
    ("FRESHSALES", "Freshsales"),
    ("ZOOM", "Zoom"),
    ("GOOGLESEARCHCONSOLE", "Google Search Console"),
    ("SALESFORCECOMMERCECLOUD", "Salesforce Commerce Cloud"),
    ("SAPCONCUR", "SAP Concur"),
    ("DYNATRACE", "Dynatrace"),
    (
        "MICROSOFTDYNAMIC365FINANCEANDOPS",
        "Microsoft Dynamics 365 Finance and Operations",
    ),
    ("MICROSOFTTEAMS", "Microsoft Teams"),
    // The NXT spelling of the product `BLACKBAUD` is published as: a type the catalog
    // publishes no listing entry of its own for
    // ([`CONNECTION_TYPES_PUBLISHED_UNDER_ANOTHER_TYPE`]), displayed under its own name by the
    // read of it that a create of the type still admits.
    ("BLACKBAUDRAISEREDGENXT", "Blackbaud Raiser's Edge NXT"),
    ("MAILCHIMP", "Mailchimp"),
    ("GITLAB", "GitLab"),
    ("PENDO", "Pendo"),
    ("PRODUCTBOARD", "Productboard"),
    ("CIRCLECI", "CircleCI"),
    ("PIPEDIVE", "Pipedrive"),
    ("SENDGRID", "Twilio SendGrid"),
    // Recorded: the catalog publishes the product under this name, which is NOT the name the
    // vendor's own documentation writes the store out as (`Azure Cosmos DB`).
    ("AZURECOSMOS", "Azure Cosmos"),
    ("AZURESQL", "Azure SQL"),
    ("BIGQUERY", "Google BigQuery"),
    // Recorded: the catalog publishes this connector under the vendor's product name, which is
    // the Raiser's Edge product rather than the vendor's own name.
    ("BLACKBAUD", "Blackbaud Raiser's Edge"),
    ("CLOUDERAHIVE", "Cloudera Hive"),
    ("CLOUDERAIMPALA", "Cloudera Impala"),
    ("CLOUDWATCH", "Amazon CloudWatch Logs"),
    ("CLOUDWATCHMETRICS", "Amazon CloudWatch"),
    ("CMDB", "ServiceNow CMDB"),
    ("DATALAKEGEN2", "Azure Data Lake Storage Gen2"),
    ("DB2", "IBM Db2"),
    ("DB2AS400", "IBM Db2 for i"),
    ("DOCUMENTDB", "Amazon DocumentDB"),
    ("DOMO", "Domo"),
    ("DYNAMODB", "Amazon DynamoDB"),
    ("GOOGLECLOUDSTORAGE", "Google Cloud Storage"),
    ("HBASE", "Apache HBase"),
    ("KUSTOMER", "Kustomer"),
    ("MICROSOFTDYNAMICS365CRM", "Microsoft Dynamics 365 CRM"),
    ("MONDAY", "monday.com"),
    ("MYSQL", "MySQL"),
    ("OKTA", "Okta"),
    ("OPENSEARCH", "OpenSearch"),
    ("ORACLE", "Oracle Database"),
    ("PIPEDRIVE", "Pipedrive"),
    ("POSTGRESQL", "PostgreSQL"),
    ("SAPHANA", "SAP HANA"),
    ("SQLSERVER", "Microsoft SQL Server"),
    ("SYNAPSE", "Azure Synapse Analytics"),
    ("TERADATA", "Teradata"),
    ("TERADATANOS", "Teradata Native Object Store"),
    ("TIMESTREAM", "Amazon Timestream"),
    ("TPCDS", "TPC-DS"),
    ("VERTICA", "Vertica"),
    // The connectors reaching an application or a model provider with a key or a token the
    // vendor issues, each displayed under the product's own name
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows).
    ("ADYEN", "Adyen"),
    ("AIRSHIP", "Airship"),
    ("AMPLITUDE", "Amplitude"),
    ("ANTHROPIC", "Anthropic"),
    ("APOLLO", "Apollo"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{connection_type_entry, CONNECTION_TYPE_CATALOG};

    /// Every connection type the service serves is displayed under a name of its own, so no
    /// read of one falls back to publishing the type under its bare modelled name.
    #[test]
    fn every_served_connection_type_is_published() {
        for entry in CONNECTION_TYPE_CATALOG {
            let published = CONNECTION_TYPE_DISPLAY_NAMES
                .iter()
                .any(|(declared, _)| *declared == entry.connection_type);
            assert!(
                published,
                "case {}: the catalog publishes a display name for every type it serves, and \
                 this one has no row",
                entry.connection_type
            );
        }
    }

    /// And nothing is published for a type the service does not serve, so the two tables
    /// name one set of connection types.
    #[test]
    fn nothing_is_published_for_a_type_that_is_not_served() {
        for (declared, display_name) in CONNECTION_TYPE_DISPLAY_NAMES {
            assert!(
                connection_type_entry(declared).is_some(),
                "case {declared}: {display_name} is published for a type the catalog does not \
                 serve"
            );
        }
    }

    /// A type whose product the catalog publishes under ANOTHER type names a type the service
    /// serves, and the type it is published under is itself one the catalog publishes a listing
    /// entry for — so the product is published exactly once and under a type that is listed.
    #[test]
    fn a_product_published_under_another_type_is_published_exactly_once() {
        for (declared, published_under) in CONNECTION_TYPES_PUBLISHED_UNDER_ANOTHER_TYPE {
            assert!(
                connection_type_entry(declared).is_some(),
                "case {declared}: the catalog serves no such type"
            );
            assert!(
                connection_type_entry(published_under).is_some(),
                "case {declared}: it is published under {published_under}, which the catalog \
                 does not serve"
            );
            assert!(
                publishes_own_listing_entry(published_under),
                "case {declared}: it is published under {published_under}, which carries no \
                 listing entry of its own either"
            );
            assert!(
                !publishes_own_listing_entry(declared),
                "case {declared}: a type published under another carries no listing entry of \
                 its own"
            );
        }
    }
}
