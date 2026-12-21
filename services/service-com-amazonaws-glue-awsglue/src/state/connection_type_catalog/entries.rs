// SPDX-License-Identifier: CC0-1.0

//! The catalog ENTRIES themselves: one row per connection type the service serves.
//!
//! `DescribeConnectionType` is a read of this catalog, so what it answers for a type is
//! the row recorded here for that type and nothing else — two types reached the same way
//! still differ in what the service publishes about them, and a name with no row is no
//! connection type at all.
//!
//! A row carries the type's own PUBLISHED data: the vendor id the connector is published
//! under, the categories a client filters the listing by, the authentication types a
//! connection of it may be created with (the values of the modelled `AuthenticationType`
//! enum, which is the key space of `AuthenticationConfigurationInput$AuthenticationType`),
//! the data operations a job may run against its source, the compute environments it can be
//! used from, and the three capability flags published beside those lists. None of it is
//! computed from the type's name or from the connectivity family it is filed under: the
//! catalog publishes these per TYPE, so two connectors reached the same way are published
//! with whatever each of them supports.
//!
//! What the row does state about the WAY a connection of the type reaches its source is the
//! connectivity [`ConnectionFamily`] — and that decides the property, option and
//! physical-placement descriptors alone, because the model's own key spaces
//! (`ConnectionPropertyKey`, the members of `PhysicalConnectionRequirements`) state those per
//! way of reaching a source rather than per product.
//!
//! The rows are the values of the modelled `ConnectionType` enum
//! ([`crate::ops::types::CONNECTION_TYPE_VALUES`]), which is the key space of
//! `ConnectionInput$ConnectionType`: a type a connection can be created with is a type this
//! read describes, and the two sets are held equal by the crate's tests. The authentication
//! types of a row are the ones the connector that reaches that product authenticates with:
//! a SaaS source whose vendor runs an OAuth2 authorization server is reached with `OAUTH2`,
//! one reached with an account's user name and password or API key pair with `BASIC`, one
//! reached with a vendor API token with `CUSTOM`, and an Amazon Web Services service with
//! the caller's own `IAM` identity.
//!
//! RECORDED catalog data. Source: the recorded `ListConnectionTypes` page, whose brief for a
//! type carries that type's published vendor id, categories and capabilities — the rows for
//! `ADOBEANALYTICS`, `ASANA`, `AZURECOSMOS`, `AZURESQL`, `BIGQUERY`, `CLOUDERAHIVE` and
//! `CLOUDERAIMPALA` are the ones that page discloses, and `BIGQUERY` is why none of this can
//! follow the family: it is read through the
//! vendor's own API and is published as a DATABASE, under this service's own vendor id, usable
//! from a federated catalog. The two Cloudera rows are why the COMPUTE ENVIRONMENTS cannot
//! follow it either: both are relational engines reached the same way as `AZURESQL`, and the
//! catalog publishes them as FEDERATED-CATALOG connectors — usable from the federated-catalog
//! environment alone, read there rather than written, and published as federating — where it
//! publishes `AZURESQL` for the Spark runtime, read and written, federating nothing. A type
//! usable from the federated-catalog environment alone is published read-only, because what
//! queries it is a catalog federation.
//! A type whose brief the recorded page does not disclose carries
//! the capability set every disclosed brief shows for a connector of its kind — the Spark
//! runtime, no federated query and no proxy of the caller's — because a flag or an environment
//! published without the catalog being recorded as publishing it claims a capability the
//! connector may not have, which is what a client gates its connector choice on.

use super::*;

/// A connector reached with the OAuth2 authorization server the vendor runs.
const OAUTH2_ONLY: &[&str] = &[AUTHENTICATION_TYPE_OAUTH2];
/// A connector reached either through the vendor's OAuth2 authorization server or with a
/// vendor API token, whichever the caller holds.
const OAUTH2_OR_API_TOKEN: &[&str] = &[AUTHENTICATION_TYPE_OAUTH2, AUTHENTICATION_TYPE_CUSTOM];
/// A connector reached either with an account's own credentials or through the vendor's
/// OAuth2 authorization server.
const BASIC_OR_OAUTH2: &[&str] = &[AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_OAUTH2];
/// A connector reached with an account's user name and password, or with an API key pair
/// supplied the same way.
const BASIC_ONLY: &[&str] = &[AUTHENTICATION_TYPE_BASIC];
/// A connector reached with a vendor API token, whose keys the connector itself defines.
const API_TOKEN: &[&str] = &[AUTHENTICATION_TYPE_CUSTOM];
/// A store Glue reaches with a driver of its own, which may be configured with an account's
/// credentials, with credentials the connector defines, or with the caller's identity.
const DRIVER_SUPPLIED: &[&str] = &[
    AUTHENTICATION_TYPE_BASIC,
    AUTHENTICATION_TYPE_CUSTOM,
    AUTHENTICATION_TYPE_IAM,
];
/// An Amazon Web Services service, reached with the identity the caller's credentials speak
/// for, so the connection carries no credentials of its own.
const IAM_ONLY: &[&str] = &[AUTHENTICATION_TYPE_IAM];
/// Amazon Redshift, which runs a view's SQL either as a database user or as the caller.
const BASIC_OR_IAM: &[&str] = &[AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_IAM];
/// A path into a VPC, which reaches no data source of its own and so takes no credentials.
const NO_CREDENTIALS: &[&str] = &[];

/// The data operations published for a source a job both reads and writes.
const READ_AND_WRITE: &[&str] = &[DATA_OPERATION_READ, DATA_OPERATION_WRITE];
/// The data operations published for a source a job only reads.
const READ_ONLY: &[&str] = &[DATA_OPERATION_READ];
/// The data operations published for an entry that reaches no data source at all.
const NO_DATA_OPERATION: &[&str] = &[];

/// The compute environments published for a connector run by the Glue Spark runtime, which is
/// every environment the recorded briefs publish for a connector of their kind.
const SPARK: &[&str] = &[COMPUTE_ENVIRONMENT_SPARK];
/// The compute environments published for a connector that is run by the Spark runtime and is
/// also queryable through a federated catalog.
const SPARK_AND_ATHENA: &[&str] = &[COMPUTE_ENVIRONMENT_SPARK, COMPUTE_ENVIRONMENT_ATHENA];
/// The compute environments published for a connector that is queryable through a FEDERATED
/// CATALOG and from no Glue runtime of its own: the engine a view's Athena dialect is validated
/// against, and a store whose connector the catalog publishes for a catalog federation rather
/// than for the Spark runtime.
const ATHENA: &[&str] = &[COMPUTE_ENVIRONMENT_ATHENA];
/// The compute environments published for a type no Glue compute environment uses: an Amazon
/// Redshift view validation is run by Redshift itself.
const NO_COMPUTE_ENVIRONMENT: &[&str] = &[];

/// The categories published for a store a job reads and writes through a driver.
const DATABASE: &[&str] = &[CATEGORY_DATABASE];
/// The categories published for an application read through its vendor's own API.
const SAAS: &[&str] = &[CATEGORY_SAAS];
/// The categories published for a record stream.
const STREAM: &[&str] = &[CATEGORY_STREAM];
/// The categories published for an endpoint files are transferred from and to.
const FILE_TRANSFER: &[&str] = &[CATEGORY_FILE_TRANSFER];
/// The categories published for a service of this cloud.
const AWS_SERVICE: &[&str] = &[CATEGORY_AWS];
/// The categories published for a path into a VPC.
const NETWORK_PATH: &[&str] = &[CATEGORY_NETWORK];
/// The categories published for a connector the customer supplies or subscribes to.
const SUBSCRIBED_CONNECTOR: &[&str] = &[CATEGORY_CONNECTOR];
/// The categories published for an engine a catalog view's SQL is validated against.
const VIEW_VALIDATION: &[&str] = &[CATEGORY_VIEW_VALIDATION];

/// One row of the service's connection-type catalog: everything the service publishes about
/// ONE connection type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionTypeEntry {
    /// The type this row is the catalog entry of — a value of the modelled `ConnectionType`
    /// enum.
    pub connection_type: &'static str,
    /// How a connection of this type reaches its source, which decides its properties,
    /// options and physical placement — and nothing the catalog publishes about the type.
    pub family: ConnectionFamily,
    /// The vendor id the catalog publishes the connector of this type under ("the name of the
    /// vendor or provider that created or maintains this connection type",
    /// `ConnectionTypeBrief$Vendor`): this service's own id
    /// ([`CONNECTOR_VENDOR_SELF`](super::CONNECTOR_VENDOR_SELF)) where it maintains the
    /// connector, and the id the connector is published under where its own vendor does.
    pub vendor: &'static str,
    /// The categories the catalog files this type under, which "help users filter and find
    /// appropriate connection types based on their use cases"
    /// (`ConnectionTypeBrief$Categories`), each a TOKEN of the catalog's own filtering
    /// vocabulary rather than a label a console renders.
    pub categories: &'static [&'static str],
    /// The authentication types a connection of this type may be created with, in the order
    /// the modelled `AuthenticationType` enum declares them.
    pub authentication_types: &'static [&'static str],
    /// The data operations a job may run against this type's source, as the values of the
    /// modelled `DataOperation` enum.
    pub data_operations: &'static [&'static str],
    /// The compute environments a connection of this type can be used from, as the values of
    /// the modelled `ComputeEnvironment` enum.
    pub compute_environments: &'static [&'static str],
    /// Whether the catalog publishes this type as one a federated catalog can query.
    pub supports_catalog_federation: bool,
    /// Whether the catalog publishes this type as one whose traffic may be routed through a
    /// proxy of the caller's.
    pub supports_custom_http_proxy: bool,
    /// Whether the catalog publishes this type as one the service authorizes itself, which is
    /// what a connection carrying no credentials of its own is reached under.
    pub supports_service_managed_authorization: bool,
}

impl ConnectionTypeEntry {
    /// The same row, published as a type a FEDERATED CATALOG can query.
    const fn federated(mut self) -> Self {
        self.supports_catalog_federation = true;
        self
    }

    /// The same row, published as a type the SERVICE ITSELF authorizes: a connection of it
    /// carries no credentials of its own, so the identity the caller's credentials speak for
    /// is what reaches the source.
    const fn service_managed(mut self) -> Self {
        self.supports_service_managed_authorization = true;
        self
    }
}

/// The catalog entry of `connection_type`, or `None` when the service serves no such
/// connection type.
pub fn connection_type_entry(connection_type: &str) -> Option<&'static ConnectionTypeEntry> {
    CONNECTION_TYPE_CATALOG
        .iter()
        .find(|entry| entry.connection_type == connection_type)
}

/// One row per connection type the service serves, in the order the modelled
/// `ConnectionType` enum declares them.
pub const CONNECTION_TYPE_CATALOG: &[ConnectionTypeEntry] = &[
    entry(
        "JDBC",
        ConnectionFamily::GenericJdbc,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "SFTP",
        ConnectionFamily::FileTransfer,
        CONNECTOR_VENDOR_SELF,
        FILE_TRANSFER,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "MONGODB",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "KAFKA",
        ConnectionFamily::Stream,
        CONNECTOR_VENDOR_SELF,
        STREAM,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "NETWORK",
        ConnectionFamily::Network,
        CONNECTOR_VENDOR_SELF,
        NETWORK_PATH,
        NO_CREDENTIALS,
        NO_DATA_OPERATION,
        SPARK,
    ),
    entry(
        "MARKETPLACE",
        ConnectionFamily::Connector,
        CONNECTOR_VENDOR_SELF,
        SUBSCRIBED_CONNECTOR,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "CUSTOM",
        ConnectionFamily::Connector,
        CONNECTOR_VENDOR_SELF,
        SUBSCRIBED_CONNECTOR,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "SALESFORCE",
        ConnectionFamily::RestSource,
        "SALESFORCE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "VIEW_VALIDATION_REDSHIFT",
        ConnectionFamily::ViewValidationRedshift,
        CONNECTOR_VENDOR_SELF,
        VIEW_VALIDATION,
        BASIC_OR_IAM,
        READ_ONLY,
        NO_COMPUTE_ENVIRONMENT,
    )
    .service_managed(),
    entry(
        "VIEW_VALIDATION_ATHENA",
        ConnectionFamily::ViewValidationAthena,
        CONNECTOR_VENDOR_SELF,
        VIEW_VALIDATION,
        IAM_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "GOOGLEADS",
        ConnectionFamily::RestSource,
        "GOOGLEADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLESHEETS",
        ConnectionFamily::RestSource,
        "GOOGLESHEETS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLEANALYTICS4",
        ConnectionFamily::RestSource,
        "GOOGLEANALYTICS4",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SERVICENOW",
        ConnectionFamily::RestSource,
        "SERVICENOW",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MARKETO",
        ConnectionFamily::RestSource,
        "MARKETO",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SAPODATA",
        ConnectionFamily::RestSource,
        "SAPODATA",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ZENDESK",
        ConnectionFamily::RestSource,
        "ZENDESK",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "JIRACLOUD",
        ConnectionFamily::RestSource,
        "JIRACLOUD",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "NETSUITEERP",
        ConnectionFamily::RestSource,
        "NETSUITEERP",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "HUBSPOT",
        ConnectionFamily::RestSource,
        "HUBSPOT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FACEBOOKADS",
        ConnectionFamily::RestSource,
        "FACEBOOKADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "INSTAGRAMADS",
        ConnectionFamily::RestSource,
        "INSTAGRAMADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ZOHOCRM",
        ConnectionFamily::RestSource,
        "ZOHOCRM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCEPARDOT",
        ConnectionFamily::RestSource,
        "SALESFORCEPARDOT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCEMARKETINGCLOUD",
        ConnectionFamily::RestSource,
        "SALESFORCEMARKETINGCLOUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ADOBEANALYTICS",
        ConnectionFamily::RestSource,
        "ADOBEANALYTICS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SLACK",
        ConnectionFamily::RestSource,
        "SLACK",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "LINKEDIN",
        ConnectionFamily::RestSource,
        "LINKEDIN",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MIXPANEL",
        ConnectionFamily::RestSource,
        "MIXPANEL",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ASANA",
        ConnectionFamily::RestSource,
        "ASANA",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "STRIPE",
        ConnectionFamily::RestSource,
        "STRIPE",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SMARTSHEET",
        ConnectionFamily::RestSource,
        "SMARTSHEET",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DATADOG",
        ConnectionFamily::RestSource,
        "DATADOG",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "WOOCOMMERCE",
        ConnectionFamily::RestSource,
        "WOOCOMMERCE",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "INTERCOM",
        ConnectionFamily::RestSource,
        "INTERCOM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SNAPCHATADS",
        ConnectionFamily::RestSource,
        "SNAPCHATADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PAYPAL",
        ConnectionFamily::RestSource,
        "PAYPAL",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "QUICKBOOKS",
        ConnectionFamily::RestSource,
        "QUICKBOOKS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FACEBOOKPAGEINSIGHTS",
        ConnectionFamily::RestSource,
        "FACEBOOKPAGEINSIGHTS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FRESHDESK",
        ConnectionFamily::RestSource,
        "FRESHDESK",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "TWILIO",
        ConnectionFamily::RestSource,
        "TWILIO",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DOCUSIGNMONITOR",
        ConnectionFamily::RestSource,
        "DOCUSIGNMONITOR",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FRESHSALES",
        ConnectionFamily::RestSource,
        "FRESHSALES",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ZOOM",
        ConnectionFamily::RestSource,
        "ZOOM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLESEARCHCONSOLE",
        ConnectionFamily::RestSource,
        "GOOGLESEARCHCONSOLE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCECOMMERCECLOUD",
        ConnectionFamily::RestSource,
        "SALESFORCECOMMERCECLOUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SAPCONCUR",
        ConnectionFamily::RestSource,
        "SAPCONCUR",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DYNATRACE",
        ConnectionFamily::RestSource,
        "DYNATRACE",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTDYNAMIC365FINANCEANDOPS",
        ConnectionFamily::RestSource,
        "MICROSOFTDYNAMIC365FINANCEANDOPS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTTEAMS",
        ConnectionFamily::RestSource,
        "MICROSOFTTEAMS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "BLACKBAUDRAISEREDGENXT",
        ConnectionFamily::RestSource,
        "BLACKBAUDRAISEREDGENXT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MAILCHIMP",
        ConnectionFamily::RestSource,
        "MAILCHIMP",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GITLAB",
        ConnectionFamily::RestSource,
        "GITLAB",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PENDO",
        ConnectionFamily::RestSource,
        "PENDO",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PRODUCTBOARD",
        ConnectionFamily::RestSource,
        "PRODUCTBOARD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "CIRCLECI",
        ConnectionFamily::RestSource,
        "CIRCLECI",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // The modelled `ConnectionType` enum declares this spelling BESIDE `PIPEDRIVE`, so the
        // catalog records both: the key space of `ConnectionInput$ConnectionType` is what a
        // connection may be created with, and a type a create admits is a type this read
        // describes.
        "PIPEDIVE",
        ConnectionFamily::RestSource,
        "PIPEDIVE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SENDGRID",
        ConnectionFamily::RestSource,
        "SENDGRID",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: a document store whose connector the service maintains, published under
        // this service's own vendor id and reached with the store's own API token.
        "AZURECOSMOS",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        API_TOKEN,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: the Spark runtime alone, and no federated query — which is why no relational
        // engine is published as supporting one unless the catalog is recorded as publishing it.
        "AZURESQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: read through the vendor's own API, yet published as a DATABASE under this
        // service's own vendor id, reached with a vendor API token, written as well as read, and
        // queryable through a federated catalog. The row that shows no member of a brief follows
        // from the way its source is reached.
        "BIGQUERY",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        API_TOKEN,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "BLACKBAUD",
        ConnectionFamily::RestSource,
        "BLACKBAUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: a relational engine the catalog publishes as a FEDERATED-CATALOG connector
        // rather than a Spark one — queryable through a federated catalog, usable from that one
        // compute environment, and read there rather than written.
        "CLOUDERAHIVE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated(),
    entry(
        // Recorded beside `CLOUDERAHIVE` and published the same way.
        "CLOUDERAIMPALA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated(),
    entry(
        "CLOUDWATCH",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "CLOUDWATCHMETRICS",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "CMDB",
        ConnectionFamily::RestSource,
        "CMDB",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DATALAKEGEN2",
        ConnectionFamily::RestSource,
        "DATALAKEGEN2",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DB2",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "DB2AS400",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "DOCUMENTDB",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "DOMO",
        ConnectionFamily::RestSource,
        "DOMO",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DYNAMODB",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "GOOGLECLOUDSTORAGE",
        ConnectionFamily::RestSource,
        "GOOGLECLOUDSTORAGE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "HBASE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "KUSTOMER",
        ConnectionFamily::RestSource,
        "KUSTOMER",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTDYNAMICS365CRM",
        ConnectionFamily::RestSource,
        "MICROSOFTDYNAMICS365CRM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MONDAY",
        ConnectionFamily::RestSource,
        "MONDAY",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MYSQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "OKTA",
        ConnectionFamily::RestSource,
        "OKTA",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "OPENSEARCH",
        ConnectionFamily::RestSource,
        "OPENSEARCH",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ORACLE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "PIPEDRIVE",
        ConnectionFamily::RestSource,
        "PIPEDRIVE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "POSTGRESQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "SAPHANA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "SQLSERVER",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "SYNAPSE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "TERADATA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "TERADATANOS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "TIMESTREAM",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "TPCDS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "VERTICA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    // The connectors reaching an application or a model provider over the vendor's own API
    // with a key or a token the vendor issues, rather than through an authorization server:
    // published like every other SaaS connector — under the vendor's own id, filed as an
    // application, read and not written, and run by the Spark runtime — and reached with the
    // credential kind the vendor's API takes, which is a vendor API token for the four whose
    // key is sent as one and an account's own key pair for the one whose API takes it as a
    // user name and password ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES) records the
    // keys each publishes).
    entry(
        "ADYEN",
        ConnectionFamily::RestSource,
        "ADYEN",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "AIRSHIP",
        ConnectionFamily::RestSource,
        "AIRSHIP",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Reached with the account's own API key and secret key, which that product's API
        // takes as a user name and a password.
        "AMPLITUDE",
        ConnectionFamily::RestSource,
        "AMPLITUDE",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ANTHROPIC",
        ConnectionFamily::RestSource,
        "ANTHROPIC",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "APOLLO",
        ConnectionFamily::RestSource,
        "APOLLO",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
];

/// One catalog row, written out so the table above reads as data: the published values of the
/// type, with the three capability flags published as `false` until the row says otherwise
/// ([`ConnectionTypeEntry::federated`], [`ConnectionTypeEntry::service_managed`]) — no recorded
/// brief publishes a proxy of the caller's for any type, so no row raises that one.
const fn entry(
    connection_type: &'static str,
    family: ConnectionFamily,
    vendor: &'static str,
    categories: &'static [&'static str],
    authentication_types: &'static [&'static str],
    data_operations: &'static [&'static str],
    compute_environments: &'static [&'static str],
) -> ConnectionTypeEntry {
    ConnectionTypeEntry {
        connection_type,
        family,
        vendor,
        categories,
        authentication_types,
        data_operations,
        compute_environments,
        supports_catalog_federation: false,
        supports_custom_http_proxy: false,
        supports_service_managed_authorization: false,
    }
}
