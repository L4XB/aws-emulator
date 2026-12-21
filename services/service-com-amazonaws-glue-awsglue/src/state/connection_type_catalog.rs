// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION TYPES this service serves, and what each one is configured with.
//!
//! `DescribeConnectionType` answers "full details of the supported options for a given
//! connection type in Glue", so the types it serves are the types a connection can be
//! created with: the values of the model's `ConnectionType` enum
//! ([`crate::ops::types::CONNECTION_TYPE_VALUES`]), which is the key space of
//! `ConnectionInput$ConnectionType`. A name outside that set names no connection type at
//! all, and a read of it is refused rather than answered.
//!
//! What a type is configured with is the CATALOG ENTRY recorded for that type
//! ([`ConnectionTypeEntry`], in [`entries`]): the entry carries the type's own PUBLISHED data
//! — the vendor id its connector is published under, the categories it is filed in, the
//! authentication types a connection of it may be created with, the data operations and
//! compute environments it supports and the capability flags published beside them — so two
//! types reached the same way still answer differently where the service publishes different
//! things about them, and a name with no entry is no connection type at all.
//!
//! The DESCRIPTORS of an entry's properties follow the connectivity FAMILY the entry names
//! ([`ConnectionFamily`]), because the model's own key spaces state those per way of
//! reaching a source rather than per product: a connection's properties are keyed by
//! `ConnectionPropertyKey` (the key of the `ConnectionProperties` map `CreateConnection`
//! takes), its physical requirements by the members of `PhysicalConnectionRequirements`,
//! and its authentication by the members of `AuthenticationConfigurationInput` and the
//! structures beneath it. What a brief PUBLISHES about a type follows the entry alone: the
//! family decides no vendor id, category, description or capability, because the catalog
//! publishes each of those per type. The per-compute-environment configuration is one entry
//! per environment the TYPE is published as supporting.
//!
//! None of this is per-account state: these are the connectors the service itself ships, so
//! every caller is served the same description of them. A CUSTOM connection type is the
//! other kind — an account-level record written by `RegisterConnectionType`, carrying its
//! own REST configuration — and is described from that record, not from here.

use std::collections::HashMap;

use super::{AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_CUSTOM, AUTHENTICATION_TYPE_OAUTH2};
use crate::ops::types::{
    AllowedValue, AuthConfiguration, Capabilities, ComputeEnvironmentConfiguration,
    ConnectorAuthenticationConfiguration, Property, RestConfiguration, Validation,
};

mod connectors;
mod entries;
mod publication;

pub use connectors::*;
pub use entries::*;
pub use publication::*;

/// The `AuthenticationType` whose credentials are the caller's own IAM identity, so the
/// connection carries none: the fourth of the modelled `AuthenticationType` values, beside
/// the three the connection tests already name ([`AUTHENTICATION_TYPE_BASIC`]).
pub const AUTHENTICATION_TYPE_IAM: &str = "IAM";

/// The `__type` tag the connection-type catalog writes onto a nested `Property`, i.e. that
/// structure's own Smithy shape name, unqualified — the same rule the Data Catalog's own
/// tags follow ([`crate::state::PRINCIPAL_PERMISSIONS_TYPE_TAG`]), so a client that
/// dispatches on the tag can identify each entry of the document.
pub const PROPERTY_TYPE_TAG: &str = "Property";

/// The `__type` tag the connection-type catalog writes onto a nested `AuthConfiguration`.
/// See [`PROPERTY_TYPE_TAG`].
const AUTH_CONFIGURATION_TYPE_TAG: &str = "AuthConfiguration";

/// The `__type` tag the connection-type catalog writes onto a nested `Capabilities`. See
/// [`PROPERTY_TYPE_TAG`].
const CAPABILITIES_TYPE_TAG: &str = "Capabilities";

/// The `__type` tag the connection-type catalog writes onto a nested `RestConfiguration`,
/// the one structure of the document only a REGISTERED type carries. See
/// [`PROPERTY_TYPE_TAG`].
pub const REST_CONFIGURATION_TYPE_TAG: &str = "RestConfiguration";

/// The `__type` tag it writes onto the nested `ConnectorAuthenticationConfiguration` a read
/// of a REGISTERED type reports the registration's own declaration as. See
/// [`PROPERTY_TYPE_TAG`].
pub const CONNECTOR_AUTHENTICATION_CONFIGURATION_TYPE_TAG: &str =
    "ConnectorAuthenticationConfiguration";

/// The phase of a connection's life at which a property's value is supplied: when the
/// connection is CREATED, which is when every property the connection ITSELF carries is
/// stated — the properties of its own configuration and the credentials it is reached with.
/// The options a Spark script passes the source and the placement a VPC states are not
/// properties of the connection's creation, so neither reports a phase.
pub const PHASE_CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// The phase of a connection's life at which a value the SERVICE supplies is supplied: the
/// authentication exchange itself, which is where a credential descriptor the caller only
/// READS takes its value — the address the user is sent to, the scope the token is asked
/// for, the client application this service registered with the provider. Such a value is no
/// part of the create, so it is reported at this phase rather than at the create's
/// ([`PHASE_CONNECTION_CREATION`]).
pub const PHASE_AUTHENTICATION: &str = "AUTHENTICATION";

/// The OAuth2 grant whose leg sends the user to the provider's authorization server for a
/// single-use code, one of the modelled `OAuth2GrantType` values: the grant whose own fields
/// the catalog reports as conditionally required ([`required_for_grants`]).
pub const OAUTH2_GRANT_AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The member of the OAuth2 configuration a conditional requirement is decided by, which is
/// the key such a condition names the grant under: `OAuth2Properties$OAuth2GrantType`, "the
/// OAuth2 grant type", so a client reading a condition addresses the same member a create
/// states the grant in.
const OAUTH2_GRANT_TYPE_CONDITION: &str = "OAuth2GrantType";

/// The type of a property's VALUE where that value is text, named by the modelled
/// `FieldDataType` values ([`crate::ops::types::FIELD_DATA_TYPE_VALUES`]) — the one
/// vocabulary this service names data types in. A property of the catalog's own SHARED
/// descriptors takes text unless the values it admits are the two boolean literals
/// ([`DATA_TYPE_BOOLEAN`]); a descriptor a CONNECTOR publishes takes the type that
/// connector's catalog records, which for a script option a job writes into a map of strings
/// is text whatever the option's values spell
/// (`crate::state::PropertySpec::property`).
pub const DATA_TYPE_STRING: &str = "STRING";

/// The type of a property's value where a SHARED descriptor admits the two boolean literals
/// alone. See [`DATA_TYPE_STRING`].
pub const DATA_TYPE_BOOLEAN: &str = "BOOLEAN";

/// The two values a BOOLEAN property admits, which is what makes a SHARED descriptor one.
const BOOLEAN_VALUES: [&str; 2] = ["true", "false"];

/// A validation that matches a property's value against patterns: the kind of check the
/// catalog declares for a value that has to be written in one form.
pub const VALIDATION_TYPE_REGEX: &str = "REGEX";

/// The three capability FLAGS a connection type is published with, beside the three
/// supported-* lists of its [`Capabilities`] document.
///
/// They are published PER TYPE, like the lists: the catalog states of each connector whether a
/// federated catalog can query it, whether its traffic may be routed through a proxy of the
/// caller's and whether the service authorizes it itself — so a connector the service SHIPS
/// carries the flags its own catalog row records ([`ConnectionTypeEntry`]), and a connector an
/// account REGISTERED the ones its registration states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityFlags {
    /// Whether a federated catalog can query a connection of the type.
    pub catalog_federation: bool,
    /// Whether the type's traffic may be routed through a proxy of the caller's.
    pub custom_http_proxy: bool,
    /// Whether the service authorizes a connection of the type itself.
    pub service_managed_authorization: bool,
}

/// The capabilities of a connection type as the catalog REPORTS them: the three supported-*
/// lists, the three capability flags published beside them, and the shape tag
/// ([`CAPABILITIES_TYPE_TAG`]).
///
/// The one place the lists and the flags are turned into a reported document, so
/// `DescribeConnectionType` and `ListConnectionTypes` cannot report the same capabilities
/// differently. Nothing here is computed FROM the lists: every value is the one its caller
/// holds for that type, because the catalog publishes each of them per type.
///
/// These THREE are the flags the catalog publishes for a connector the service SHIPS, and no
/// other is filled in here: the document is reference data a client branches on, so a flag the
/// service does not publish is not written under a value of this emulator's own. A connector an
/// account REGISTERED carries one flag more, which its registration is what states
/// ([`registered_connector_capabilities`]).
#[must_use]
pub fn reported_capabilities(
    supported_authentication_types: Vec<String>,
    supported_data_operations: Vec<String>,
    supported_compute_environments: Vec<String>,
    flags: CapabilityFlags,
) -> Capabilities {
    Capabilities {
        supported_authentication_types,
        supported_data_operations,
        supported_compute_environments,
        supports_catalog_federation: Some(flags.catalog_federation),
        supports_custom_http_proxy: Some(flags.custom_http_proxy),
        supports_service_managed_authorization: Some(flags.service_managed_authorization),
        supports_resource_retrieval: None,
        __type: Some(CAPABILITIES_TYPE_TAG.to_string()),
    }
}

/// The capabilities of a connector an account REGISTERED: the flags every connection type
/// carries ([`reported_capabilities`]) and, beside them, whether the connector RETRIEVES the
/// resources of its source — enumerates the entities reachable through it, rather than
/// reading the one entity a job names.
///
/// The flag belongs to a REGISTERED connector alone, because a registration is what declares
/// how the connector's entities are retrieved (`RegisterConnectionTypeRequest$RestConfiguration`,
/// "HTTP request and response configuration, validation endpoint, and ENTITY configurations
/// for REST based data source"): the catalog of connectors the service ships publishes no such
/// flag, so neither read of one reports it. This service holds a route to no connector's
/// resources, so a registered connector is reported as retrieving none, for the same reason
/// nothing is reported as supporting a proxy of the caller's.
#[must_use]
pub fn registered_connector_capabilities(capabilities: Capabilities) -> Capabilities {
    Capabilities {
        supports_resource_retrieval: Some(false),
        ..capabilities
    }
}

/// The Glue Spark runtime, one of the modelled `ComputeEnvironment` values
/// ([`crate::ops::types::COMPUTE_ENVIRONMENT_VALUES`]).
const COMPUTE_ENVIRONMENT_SPARK: &str = "SPARK";
/// The Glue Python shell runtime; see [`COMPUTE_ENVIRONMENT_SPARK`].
const COMPUTE_ENVIRONMENT_PYTHON: &str = "PYTHON";
/// The Athena runtime; see [`COMPUTE_ENVIRONMENT_SPARK`].
const COMPUTE_ENVIRONMENT_ATHENA: &str = "ATHENA";

/// A read of the data source, one of the modelled `DataOperation` values
/// ([`crate::ops::types::DATA_OPERATION_VALUES`]).
const DATA_OPERATION_READ: &str = "READ";
/// A write to the data source; see [`DATA_OPERATION_READ`].
const DATA_OPERATION_WRITE: &str = "WRITE";

/// A property the caller supplies, one of the modelled `PropertyType` values
/// ([`crate::ops::types::PROPERTY_TYPE_VALUES`]).
const PROPERTY_TYPE_USER_INPUT: &str = "USER_INPUT";
/// A property whose value is a credential; see [`PROPERTY_TYPE_USER_INPUT`].
const PROPERTY_TYPE_SECRET: &str = "SECRET";
/// A property the service itself supplies, which the caller reads rather than sets; see
/// [`PROPERTY_TYPE_USER_INPUT`].
const PROPERTY_TYPE_READ_ONLY: &str = "READ_ONLY";

/// How a connection of some type REACHES its data source. Every connection type the
/// service serves belongs to exactly one family, and the family decides the property,
/// option and physical-placement descriptors the type is described with, together with the
/// compute environments that can use it — two engines reached over JDBC are configured with
/// the same keys. What the family does NOT decide is the type's own catalog data: the
/// source it reaches and the credentials it takes come from the type's
/// [`ConnectionTypeEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionFamily {
    /// A data store reached over JDBC by a JDBC URL the caller writes out: the legacy
    /// `JDBC` kind the Data Catalog has always carried.
    GenericJdbc,
    /// A relational engine reached over JDBC by host, port and database name.
    Relational,
    /// A document store reached by one connection URL.
    DocumentStore,
    /// A record stream reached by its bootstrap servers.
    Stream,
    /// A file transfer endpoint reached by host and port.
    FileTransfer,
    /// An Amazon Web Services service reached with the caller's own IAM identity, which
    /// carries no credentials of its own.
    AwsService,
    /// A path into a VPC that carries no data source of its own, so what it is configured
    /// with is its physical placement alone.
    Network,
    /// A connector the customer supplies or subscribes to in Amazon Web Services
    /// Marketplace, which brings its own driver.
    Connector,
    /// A REST data source — a SaaS application or an HTTPS-reached store — read through its
    /// own API.
    RestSource,
    /// The engine a catalog view's Amazon Redshift dialect is validated against.
    ViewValidationRedshift,
    /// The engine a catalog view's Athena dialect is validated against.
    ViewValidationAthena,
}

/// The family `connection_type` is reached by, or `None` when it is no connection type this
/// service serves — read off that type's catalog entry
/// ([`connection_type_entry`]), which is the only place a type is recorded.
pub fn connection_type_family(connection_type: &str) -> Option<ConnectionFamily> {
    connection_type_entry(connection_type).map(|entry| entry.family)
}

/// The authentication the SERVICE supplies for a connection of `connection_type` whose create
/// states none, or `None` wherever the credentials are the client's to state.
///
/// A create states credentials in `AuthenticationConfigurationInput`, and a type the catalog
/// publishes as reachable with the caller's own identity ALONE
/// ([`AUTHENTICATION_TYPE_IAM`]) leaves it nothing to state: such a connection "carries no
/// credentials of its own", so the one authentication it is reached with is known from the
/// type and is what a read of the connection reports. A type published with any other
/// authentication type, or with a choice of several, is reached with credentials only the
/// client holds, so a create that states none leaves the connection with no authentication
/// configuration at all.
pub fn service_supplied_authentication_type(connection_type: &str) -> Option<&'static str> {
    match connection_type_entry(connection_type)?.authentication_types {
        [published] if *published == AUTHENTICATION_TYPE_IAM => Some(AUTHENTICATION_TYPE_IAM),
        _ => None,
    }
}

/// Whether a connection of `connection_type` whose definition states `stated` as its
/// `AuthenticationType` carries NO credentials of its own, i.e. is reached with the identity
/// the caller's credentials speak for: either the definition states that authentication and the
/// catalog publishes it for the type, or the definition states none and the type is published
/// as taking it alone ([`service_supplied_authentication_type`]).
pub fn carries_no_credentials(connection_type: &str, stated: Option<&str>) -> bool {
    match stated {
        Some(stated) => {
            stated == AUTHENTICATION_TYPE_IAM
                && connection_type_entry(connection_type).is_some_and(|entry| {
                    entry
                        .authentication_types
                        .contains(&AUTHENTICATION_TYPE_IAM)
                })
        }
        None => service_supplied_authentication_type(connection_type).is_some(),
    }
}

/// The compute environments a connection of `connection_type` is compatible with
/// (`Connection$CompatibleComputeEnvironments`, "a list of compute environments compatible
/// with the connection"), or `None` for a type published as usable from none at all.
///
/// Compatibility is a property of the connection TYPE, so this is the very list the catalog
/// publishes for that type ([`ConnectionTypeEntry::compute_environments`]) and the one
/// `DescribeConnectionType` and `ListConnectionTypes` report in their `Capabilities` — a read
/// of a connection and a read of its type cannot disagree about where the connection can be
/// used.
pub fn compatible_compute_environments(connection_type: &str) -> Option<Vec<String>> {
    let published = connection_type_entry(connection_type)?.compute_environments;
    (!published.is_empty()).then(|| published_values(published))
}

/// Everything `DescribeConnectionType` reports about one connection type — a connector the
/// service itself ships ([`describe_connection_type`]) or one this account registered
/// ([`RegisteredConnectionTypeEntry::details`]).
#[derive(Debug, Clone)]
pub struct ConnectionTypeDetails {
    /// The type described, as the request named it.
    pub connection_type: String,
    /// What a connection of this type connects to, or `None` where nothing states it — a
    /// custom type whose registration carried no `Description`.
    pub description: Option<String>,
    /// The authentication types, data operations and compute environments it supports.
    pub capabilities: Capabilities,
    /// The properties a create of this type sets in `ConnectionInput$ConnectionProperties`.
    pub connection_properties: HashMap<String, Property>,
    /// The options a Spark ETL script passes this connection's data source.
    pub connection_options: HashMap<String, Property>,
    /// How credentials are supplied, or `None` for a type that takes none.
    pub authentication_configuration: Option<AuthConfiguration>,
    /// One entry per compute environment the type supports.
    pub compute_environment_configurations: HashMap<String, ComputeEnvironmentConfiguration>,
    /// Where in a VPC the connection sits: the placement every connection may state.
    pub physical_connection_requirements: HashMap<String, Property>,
    /// The create properties the ATHENA runtime addresses by keys of its own, under those
    /// keys — the properties "specific to the Athena compute environment" — or `None` where
    /// that runtime addresses every property by the key the create states it under.
    pub athena_connection_properties: Option<HashMap<String, Property>>,
    /// The same for the Python shell runtime; see [`Self::athena_connection_properties`].
    pub python_connection_properties: Option<HashMap<String, Property>>,
    /// The same for the Spark runtime; see [`Self::athena_connection_properties`].
    pub spark_connection_properties: Option<HashMap<String, Property>>,
    /// How the connector's requests and responses are interpreted, which a type carries
    /// only where it was REGISTERED with one (`RegisterConnectionType`): `None` for every
    /// connector the service itself ships.
    pub rest_configuration: Option<RestConfiguration>,
    /// The authentication the connector itself declares, which a type carries only where a
    /// registration declared it: the declaration the descriptors of
    /// [`Self::authentication_configuration`] are composed from, reported beside them.
    pub connector_authentication_configuration: Option<ConnectorAuthenticationConfiguration>,
    /// The human-readable name of the type, as the catalog publishes it.
    pub display_name: Option<String>,
    /// The vendor id of the connector, or `None` where nothing states one — a type an
    /// account registered, whose registration names no vendor.
    pub vendor: Option<String>,
    /// The categories the type belongs to, which a caller filters the types by.
    pub categories: Vec<String>,
}

/// What a LISTING of the service's connection types reports about ONE of them: the type's
/// own identity, what a connection of it connects to and what it supports.
///
/// These are the three things the service states about a connection type whichever kind it
/// is, so a listing and a read of one type are composed from the SAME summary
/// ([`ConnectionTypeEntry::summary`] for a connector the service ships,
/// [`RegisteredConnectionTypeEntry::summary`] for one this account registered) and cannot
/// disagree about them. What a read adds beyond the summary is the per-property descriptors
/// of the create, which a listing does not report ([`ConnectionTypeDetails`]).
#[derive(Debug, Clone)]
pub struct ConnectionTypeSummary {
    /// The type summarised, as the service records its name.
    pub connection_type: String,
    /// What a connection of this type connects to, or `None` where nothing states it — a
    /// custom type whose registration carried no `Description`.
    pub description: Option<String>,
    /// The authentication types, data operations and compute environments it supports.
    pub capabilities: Capabilities,
    /// The human-readable name of the type, as the catalog publishes it.
    pub display_name: Option<String>,
    /// The vendor id of the connector, or `None` where nothing states one.
    pub vendor: Option<String>,
    /// The categories the type belongs to, as the catalog's own category tokens.
    pub categories: Vec<String>,
    /// Where the service's own documentation describes what a connection of this type is
    /// configured with, or `None` for a connector the service neither maintains nor
    /// documents — one the source's own vendor publishes, or one an account registered.
    pub documentation_url: Option<String>,
}

/// Everything the service knows about `connection_type`, or `None` when it serves no such
/// connection type: the catalog entry recorded for that type, with the descriptors the way
/// it reaches its source carries.
pub fn describe_connection_type(connection_type: &str) -> Option<ConnectionTypeDetails> {
    let entry = connection_type_entry(connection_type)?;
    let family = entry.family;
    // What the connector itself publishes, over what every connector reached the same way
    // publishes: the catalog records one row per connector, so a read of one type answers
    // that connector's own descriptors wherever it records any.
    let profile = connector_profile(connection_type);
    let summary = entry.summary();
    let mut capabilities = summary.capabilities;
    // A read of ONE connection type states whether the connector RETRIEVES the resources of
    // its source — enumerates the entities reachable through it. This service holds a route
    // to no connector's resources, so no connector it ships retrieves any, exactly as no
    // connector an account registered does ([`registered_connector_capabilities`]).
    capabilities.supports_resource_retrieval = Some(false);
    let connection_options = match profile {
        Some(profile) => profile.published_connection_options(family.connection_options()),
        None => family.connection_options(),
    };
    let compute_environment_configurations =
        family.compute_environment_configurations(&capabilities, &connection_options);
    let authentication_configuration =
        authentication_configuration(entry.authentication_types, family, profile);
    let shared_properties =
        family.connection_properties(takes_stored_credentials(entry.authentication_types));
    let connection_properties = match profile {
        Some(profile) => profile.published_connection_properties(shared_properties),
        None => shared_properties,
    };
    let environment_properties = |environment: &str| {
        environment_connection_properties(&capabilities, &connection_properties, family, environment)
    };
    Some(ConnectionTypeDetails {
        connection_type: summary.connection_type,
        description: summary.description,
        athena_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_ATHENA),
        python_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_PYTHON),
        spark_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_SPARK),
        // A connector the service ships is published with the flags the catalog publishes for
        // it and no other, which are the ones its brief carries too
        // ([`reported_capabilities`]).
        capabilities,
        connection_properties: at_connection_creation(connection_properties),
        connection_options,
        authentication_configuration,
        compute_environment_configurations,
        physical_connection_requirements: family.physical_connection_requirements(),
        // A connector the service ships is reached by the driver it ships with, not by a
        // REST configuration an account registered for it, and the authentication it takes
        // is the one the service publishes rather than one a registration declared.
        rest_configuration: None,
        connector_authentication_configuration: None,
        display_name: summary.display_name,
        vendor: summary.vendor,
        categories: summary.categories,
    })
}

/// The create properties the runtime named here addresses by keys of ITS OWN, under those
/// keys: the properties "specific to" that compute environment, which are the ones the
/// environment renames ([`ConnectionFamily::property_name_overrides`]). `None` where the type
/// is not published as usable from that environment at all, or where that environment
/// addresses every property by the key the create states it under — a type that publishes no
/// property of its own for an environment reports no map for it rather than an empty one.
fn environment_connection_properties(
    capabilities: &Capabilities,
    connection_properties: &HashMap<String, Property>,
    family: ConnectionFamily,
    environment: &str,
) -> Option<HashMap<String, Property>> {
    if !capabilities
        .supported_compute_environments
        .iter()
        .any(|supported| supported == environment)
    {
        return None;
    }
    let renamed = family.property_name_overrides(environment);
    let properties: HashMap<String, Property> = renamed
        .iter()
        .filter_map(|(property, key)| {
            let described = connection_properties.get(property)?;
            Some((
                key.clone(),
                created_with(Property {
                    name: key.clone(),
                    display_name: Some(display_label(key)),
                    ..described.clone()
                }),
            ))
        })
        .collect();
    (!properties.is_empty()).then_some(properties)
}

impl ConnectionTypeEntry {
    /// The capabilities of a connection of this type, as `DescribeConnectionType` and
    /// `ListConnectionTypes` both report them: every list and every flag is the value this
    /// type's own catalog row records, because the catalog publishes what a connector supports
    /// per connector and not per way of reaching a source.
    pub fn capabilities(&self) -> Capabilities {
        reported_capabilities(
            published_values(self.authentication_types),
            published_values(self.data_operations),
            published_values(self.compute_environments),
            self.capability_flags(),
        )
    }

    /// The capability flags this type is published with, as its own catalog row records them.
    pub fn capability_flags(&self) -> CapabilityFlags {
        CapabilityFlags {
            catalog_federation: self.supports_catalog_federation,
            custom_http_proxy: self.supports_custom_http_proxy,
            service_managed_authorization: self.supports_service_managed_authorization,
        }
    }

    /// What the service states about this type wherever it states it: its name, what a
    /// connection of it connects to, and what it supports — the summary a LISTING reports
    /// and a read of this one type is composed from.
    ///
    /// Every member is the catalog's own record of THIS type: the DISPLAY NAME is the product
    /// as the catalog publishes it ([`connection_type_display_name`]), the VENDOR is the id the
    /// connector is published under and the CATEGORIES the tokens the type is filed in, both
    /// off its own row, and the DOCUMENTATION ADDRESS is the one the catalog publishes for a
    /// type this service maintains the connector of ([`connection_type_documentation_url`]).
    pub fn summary(&self) -> ConnectionTypeSummary {
        ConnectionTypeSummary {
            connection_type: self.connection_type.to_string(),
            description: Some(self.published_description()),
            capabilities: self.capabilities(),
            display_name: Some(connection_type_display_name(self.connection_type).to_string()),
            vendor: Some(self.vendor.to_string()),
            categories: published_values(self.categories),
            documentation_url: connection_type_documentation_url(
                self.connection_type,
                self.vendor == CONNECTOR_VENDOR_SELF,
            ),
        }
    }

    /// What the catalog publishes about the product a connection of this type reaches.
    ///
    /// The vendor's own published account of the product where the catalog records one for the
    /// type ([`connection_type_description`]), and otherwise the catalog's own entry line over
    /// the name the type is displayed under ([`catalog_entry_description`]) — the two forms the
    /// recorded catalog publishes, both keyed by the type and neither composed from the way its
    /// source is reached.
    fn published_description(&self) -> String {
        if let Some(published) = connection_type_description(self.connection_type) {
            return published.to_string();
        }
        catalog_entry_description(connection_type_display_name(self.connection_type))
    }
}

/// The published values of one catalog row's list member, as a reported document carries them.
fn published_values(values: &[&'static str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

impl ConnectionFamily {
    /// The data operations a job may run against a source of this family. A REST source is
    /// read; a store Glue has a driver for is read and written; a VPC path carries no data
    /// of its own, so neither.
    ///
    /// This is what the WAY of reaching a source allows, which is what the option descriptors
    /// of such a connection are scoped by and what a connector an account REGISTERED supports,
    /// its registration declaring no operation of its own. What the catalog PUBLISHES for a
    /// connector the service ships is that type's own recorded value instead
    /// ([`ConnectionTypeEntry::data_operations`]).
    pub fn supported_data_operations(self) -> Vec<String> {
        let operations: &[&str] = match self {
            Self::GenericJdbc
            | Self::Relational
            | Self::DocumentStore
            | Self::Stream
            | Self::FileTransfer
            | Self::AwsService
            | Self::Connector => &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
            Self::RestSource | Self::ViewValidationRedshift | Self::ViewValidationAthena => {
                &[DATA_OPERATION_READ]
            }
            Self::Network => &[],
        };
        operations.iter().map(|value| value.to_string()).collect()
    }

    /// The compute environments that can use a connection of this family: the Spark runtime
    /// wherever Glue has a driver for the source, the Python shell where the source is
    /// reached by a JDBC engine, and Athena where the source is queryable through a
    /// federated catalog.
    ///
    /// A source read through the VENDOR'S OWN REST API is reached by the connector Glue
    /// ships for it, and that connector is a Spark one: the Spark runtime is the only
    /// environment such a type is usable from, so neither a connector the service ships for
    /// a SaaS source nor a REST integration an account registered reports any other. An
    /// environment a type is not usable from is an environment a caller would configure a
    /// job it cannot run in, so the set reported is the one the type supports and nothing
    /// wider.
    ///
    /// This is what the WAY of reaching a source allows, which is what a connector an account
    /// REGISTERED is usable from, its registration declaring no environment of its own. What
    /// the catalog PUBLISHES for a connector the service ships is that type's own recorded
    /// value instead ([`ConnectionTypeEntry::compute_environments`]).
    pub fn supported_compute_environments(self) -> Vec<String> {
        let environments: &[&str] = match self {
            Self::Relational | Self::AwsService | Self::Connector => &[
                COMPUTE_ENVIRONMENT_SPARK,
                COMPUTE_ENVIRONMENT_PYTHON,
                COMPUTE_ENVIRONMENT_ATHENA,
            ],
            Self::GenericJdbc | Self::Network => {
                &[COMPUTE_ENVIRONMENT_SPARK, COMPUTE_ENVIRONMENT_PYTHON]
            }
            Self::DocumentStore | Self::Stream | Self::FileTransfer | Self::RestSource => {
                &[COMPUTE_ENVIRONMENT_SPARK]
            }
            Self::ViewValidationAthena => &[COMPUTE_ENVIRONMENT_ATHENA],
            // A Redshift view validation is run by Redshift itself, which is no Glue
            // compute environment.
            Self::ViewValidationRedshift => &[],
        };
        environments.iter().map(|value| value.to_string()).collect()
    }

    /// The properties a create of a connection of this family sets, keyed as the create
    /// keys them: by a value of the modelled `ConnectionPropertyKey` enum, which is the key
    /// of `ConnectionInput$ConnectionProperties`.
    ///
    /// `takes_stored_credentials` says whether the credentials the TYPE takes may be held
    /// in a Secrets Manager secret instead of on the connection, which is one more property
    /// of the create wherever that is so.
    pub fn connection_properties(self, takes_stored_credentials: bool) -> HashMap<String, Property> {
        let mut properties = match self {
            Self::GenericJdbc => vec![
                required_input(
                    "JDBC_CONNECTION_URL",
                    "The JDBC URL of the data store this connection reaches.",
                ),
                optional_input(
                    "JDBC_DRIVER_JAR_URI",
                    "The Amazon S3 location of the JDBC driver this connection loads.",
                ),
                optional_input(
                    "JDBC_DRIVER_CLASS_NAME",
                    "The class name of the JDBC driver this connection loads.",
                ),
                enforce_ssl_property(),
                optional_input(
                    "CUSTOM_JDBC_CERT",
                    "The Amazon S3 location of the certificate the data store presents.",
                ),
            ],
            Self::Relational => vec![
                required_input("HOST", "The host name of the database server."),
                required_input("PORT", "The port the database server listens on."),
                optional_input("DATABASE", "The name of the database to connect to."),
                enforce_ssl_property(),
            ],
            Self::DocumentStore => vec![
                required_input(
                    "CONNECTION_URL",
                    "The URL of the document store this connection reaches.",
                ),
                optional_input("DATABASE", "The name of the database to connect to."),
            ],
            Self::Stream => vec![
                required_input(
                    "KAFKA_BOOTSTRAP_SERVERS",
                    "The comma-separated host and port pairs of the stream's bootstrap servers.",
                ),
                allowing(
                    defaulting(
                        optional_input(
                            "KAFKA_SSL_ENABLED",
                            "Whether the connection to the bootstrap servers is encrypted.",
                        ),
                        "true",
                    ),
                    &["true", "false"],
                ),
                optional_input(
                    "KAFKA_CUSTOM_CERT",
                    "The Amazon S3 location of the certificate the bootstrap servers present.",
                ),
                optional_input(
                    "KAFKA_SASL_MECHANISM",
                    "The SASL mechanism the client authenticates to the stream with.",
                ),
            ],
            Self::FileTransfer => vec![
                required_input("HOST", "The host name of the file transfer endpoint."),
                defaulting(
                    optional_input("PORT", "The port the file transfer endpoint listens on."),
                    "22",
                ),
            ],
            Self::AwsService => vec![
                optional_input(
                    "REGION",
                    "The Region the service is reached in, when it is not the Region the job \
                     runs in.",
                ),
                role_arn_property(),
            ],
            Self::Network => Vec::new(),
            Self::Connector => vec![
                required_input(
                    "CONNECTOR_URL",
                    "The location of the connector this connection loads.",
                ),
                allowing(
                    required_input(
                        "CONNECTOR_TYPE",
                        "The interface the connector implements.",
                    ),
                    &["JDBC", "SPARK", "MARKETPLACE_ATHENA", "CUSTOM_ATHENA"],
                ),
                required_input(
                    "CONNECTOR_CLASS_NAME",
                    "The entry-point class of the connector this connection loads.",
                ),
            ],
            Self::RestSource => vec![
                required_input(
                    "ENDPOINT",
                    "The base URL of the data source's API.",
                ),
                optional_input(
                    "ENDPOINT_TYPE",
                    "The kind of endpoint the base URL addresses.",
                ),
                optional_input(
                    "INSTANCE_ID",
                    "The tenant of the data source this connection reaches, where the source \
                     serves more than one.",
                ),
                // A connection reached by REST requests reaches the source, and the secret
                // holding its credentials, as a ROLE rather than as the caller — which is a
                // property of the create for every such type, a connector the service ships
                // included, exactly as it is for one an account registered
                // ([`RegisteredConnectionTypeEntry::connection_property_descriptors`]).
                role_arn_property(),
            ],
            Self::ViewValidationRedshift => vec![
                optional_input(
                    "CLUSTER_IDENTIFIER",
                    "The provisioned cluster that runs the view's SQL.",
                ),
                optional_input(
                    "WORKGROUP_NAME",
                    "The serverless workgroup that runs the view's SQL.",
                ),
                optional_input("DATABASE", "The database the view's SQL is run against."),
            ],
            Self::ViewValidationAthena => vec![
                optional_input(
                    "WORKGROUP_NAME",
                    "The workgroup that runs the view's SQL.",
                ),
                optional_input(
                    "REGION",
                    "The Region the workgroup is reached in, when it is not the Region the \
                     validation runs in.",
                ),
            ],
        };
        if takes_stored_credentials {
            properties.push(optional_input(
                "SECRET_ID",
                "The name or ARN of the Secrets Manager secret holding this connection's \
                 credentials.",
            ));
        }
        property_map(properties)
    }

    /// The options a Spark ETL script passes a data source of this family in the connection
    /// options map, which is what `ConnectionOptions` reports. These are the script's own
    /// keys, not the create's: the model keys them with no enum.
    pub fn connection_options(self) -> HashMap<String, Property> {
        let options = match self {
            Self::GenericJdbc | Self::Relational => vec![
                scoped(
                    optional_input("dbtable", "The table in the database to read or write."),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                scoped(
                    optional_input("query", "The query whose result set is read."),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::DocumentStore => vec![
                scoped(
                    required_input("database", "The database a job reads or writes."),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                scoped(
                    required_input("collection", "The collection a job reads or writes."),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                // How a READ of the collection is split across the cluster, which is the
                // driver's own setting and so is scoped to the read alone.
                scoped(
                    optional_input(
                        "partitioner",
                        "The partitioner a read splits the collection across the cluster with.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    optional_input(
                        "partitionerOptions.partitionKey",
                        "The field the partitioner splits the collection on.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    optional_input(
                        "partitionerOptions.partitionSizeMB",
                        "The size in megabytes of each partition the collection is read in.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::Stream => vec![
                required_input("topicName", "The topic to read or write."),
                allowing(
                    defaulting(
                        optional_input(
                            "startingOffsets",
                            "Where in the topic a read starts.",
                        ),
                        "latest",
                    ),
                    &["earliest", "latest"],
                ),
            ],
            Self::FileTransfer => vec![required_input(
                "path",
                "The path on the endpoint that is read or written.",
            )],
            Self::AwsService | Self::RestSource => vec![
                scoped(
                    required_input(ENTITY_NAME_OPTION, ENTITY_NAME_DESCRIPTION),
                    &self
                        .supported_data_operations()
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<&str>>(),
                ),
                optional_input(
                    "API_VERSION",
                    "The version of the data source's API the entity is read through.",
                ),
                scoped(
                    optional_input(
                        "SELECTED_FIELDS",
                        "The fields of the entity that are read.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    optional_input(
                        "FILTER_PREDICATE",
                        "The predicate rows are filtered by before they are read.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::Connector => vec![required_input(
                "className",
                "The class of the connector the source is read and written through.",
            )],
            Self::Network | Self::ViewValidationRedshift | Self::ViewValidationAthena => {
                Vec::new()
            }
        };
        property_map(options)
    }

    /// One configuration per compute environment the family supports, each carrying that
    /// environment's own options and the keys that environment addresses the type's create
    /// properties by ([`Self::property_name_overrides`]) — the empty map where an environment
    /// renames nothing, because an empty override is what "nothing is renamed in this
    /// environment" says.
    pub fn compute_environment_configurations(
        self,
        capabilities: &Capabilities,
        connection_options: &HashMap<String, Property>,
    ) -> HashMap<String, ComputeEnvironmentConfiguration> {
        capabilities
            .supported_compute_environments
            .iter()
            .map(|environment| {
                (
                    environment.clone(),
                    ComputeEnvironmentConfiguration {
                        name: environment.clone(),
                        description: compute_environment_description(environment).to_string(),
                        compute_environment: environment.clone(),
                        supported_authentication_types: capabilities
                            .supported_authentication_types
                            .clone(),
                        connection_options: connection_options.clone(),
                        connection_property_name_overrides: self
                            .property_name_overrides(environment),
                        connection_option_name_overrides: HashMap::new(),
                        connection_properties_required_overrides: Vec::new(),
                        physical_connection_properties_required: Some(
                            self.physical_placement_required(),
                        ),
                    },
                )
            })
            .collect()
    }

    /// The keys the compute environment named here addresses a connection of this family's
    /// CREATE PROPERTIES by, where they are not the keys the create states them under.
    ///
    /// A runtime reaches the source through the DRIVER the way of reaching that source calls
    /// for, and a driver names its own settings: the Spark runtime hands a document store's
    /// driver the store's address and a JDBC driver its encryption setting under the keys
    /// those drivers define, so the configuration states that key beside the create's. Which
    /// settings are renamed therefore follows the way the source is reached and not the
    /// individual product, and an environment that renames nothing states an empty map.
    pub fn property_name_overrides(self, environment: &str) -> HashMap<String, String> {
        if environment != COMPUTE_ENVIRONMENT_SPARK {
            return HashMap::new();
        }
        let renamed: &[(&str, &str)] = match self {
            Self::DocumentStore => &[("CONNECTION_URL", "connection.uri")],
            Self::GenericJdbc | Self::Relational => &[("JDBC_ENFORCE_SSL", "ssl")],
            _ => &[],
        };
        renamed
            .iter()
            .map(|(property, key)| ((*property).to_string(), (*key).to_string()))
            .collect()
    }

    /// Whether a connection of this family reaches its source by REST requests the connector
    /// itself writes, which is what makes WHERE a property sits in such a request, and the
    /// key it is sent under there, something the catalog states about it at all (the modelled
    /// `PropertyLocation`: "where this property should be included in REST requests").
    pub fn reached_by_rest_requests(self) -> bool {
        matches!(self, Self::RestSource)
    }

    /// Whether a create of this family MUST state where in a VPC the connection sits. A VPC
    /// path is nothing BUT its placement, where a source that can also be reached over the
    /// public API of its own endpoint leaves it optional.
    fn physical_placement_required(self) -> bool {
        matches!(self, Self::Network)
    }

    /// Where in a VPC a connection of this family sits, keyed by the members of the modelled
    /// `PhysicalConnectionRequirements` structure — the placement every connection may state,
    /// required only where the connection is nothing but that placement
    /// ([`Self::physical_placement_required`]).
    pub fn physical_connection_requirements(self) -> HashMap<String, Property> {
        let required = self.physical_placement_required();
        let describe = |name: &str| {
            let placement = if required {
                required_input(name, name)
            } else {
                optional_input(name, name)
            };
            // The catalog publishes no label of its own for a placement: what the value is,
            // is the member of the modelled `PhysicalConnectionRequirements` structure it is
            // keyed by, so the label is that member's own name.
            labelled(placement, name)
        };
        // What each placement IS, as the catalog publishes it: the member of
        // `PhysicalConnectionRequirements` the placement is keyed by, which is the whole of
        // what the catalog states about it — the placements are the one part of the document
        // the catalog describes by naming, so the description is that name and not a sentence
        // composed about it.
        property_map(vec![
            describe("SubnetId"),
            describe("SecurityGroupIdList"),
            describe("AvailabilityZone"),
        ])
    }
}

/// A data store a job reads and writes through a driver of this service's own.
const CATEGORY_DATABASE: &str = "DATABASE";
/// A record stream.
const CATEGORY_STREAM: &str = "STREAM";
/// An endpoint files are transferred from and to.
const CATEGORY_FILE_TRANSFER: &str = "FILE_TRANSFER";
/// A service of this cloud.
const CATEGORY_AWS: &str = "AWS";
/// A path into a VPC, which carries no data source of its own.
const CATEGORY_NETWORK: &str = "NETWORK";
/// A connector the customer supplies or subscribes to.
const CATEGORY_CONNECTOR: &str = "CUSTOM";
/// An application read through the vendor's own API: the one category token a recorded
/// listing shows, which is why every other is written in that same token form.
const CATEGORY_SAAS: &str = "SAAS";
/// An engine a catalog view's SQL is validated against.
const CATEGORY_VIEW_VALIDATION: &str = "VIEW_VALIDATION";

/// The published logo ASSET of `connection_type`: the asset named after the type where the
/// catalog publishes one of its own for it, and the shared default asset where it does not
/// ([`has_own_logo_asset`]).
///
/// Which of the two a type resolves to is catalog data, so a client that keys on the shared
/// default asset to detect "this type has no logo of its own" can tell the two cases apart.
#[must_use]
pub fn connection_type_logo_asset(connection_type: &str) -> String {
    if has_own_logo_asset(connection_type) {
        format!("{connection_type}{CONNECTION_TYPE_LOGO_SUFFIX}")
    } else {
        format!("{DEFAULT_LOGO_ASSET}{CONNECTION_TYPE_LOGO_SUFFIX}")
    }
}

/// Where the logo of `connection_type` is published, as both reads of a connection type
/// report it (`ConnectionTypeBrief$LogoUrl`, "the URL of the logo associated with a
/// connection type"): the address of that type's published asset
/// ([`connection_type_logo_asset`]) on the endpoint this emulator serves, so a client that
/// renders a connection-type tile is led back here and never to a host outside it.
///
/// `endpoint` is the base address of this emulator (`ctx.endpoint()`); the rest of the
/// address is the published asset, so the logo of a type is at the same address on every read
/// and every type with no logo of its own resolves to the one shared asset.
#[must_use]
pub fn connection_type_logo_url(endpoint: &str, connection_type: &str) -> String {
    format!(
        "{}/{CONNECTION_TYPE_LOGO_PREFIX}/{}",
        endpoint.trim_end_matches('/'),
        connection_type_logo_asset(connection_type)
    )
}

/// The segment of a published logo address that says what the address is OF.
const CONNECTION_TYPE_LOGO_PREFIX: &str = "connection-types";

/// The asset every connection type the catalog publishes no logo of its own for resolves to:
/// the catalog's ONE shared default logo, named for what it is.
const DEFAULT_LOGO_ASSET: &str = "DEFAULTLOGO";

/// What a published logo asset is named with: the image format the catalog publishes its
/// logos in.
const CONNECTION_TYPE_LOGO_SUFFIX: &str = ".svg";

/// Whether credentials of one of these authentication types may be held in a Secrets
/// Manager secret: the two credential kinds the model documents a `SecretArn` as an
/// alternative to ("for supplying basic auth credentials when NOT providing a `SecretArn`
/// value" — `BasicAuthenticationCredentials`), and the OAuth2 credentials stored the same
/// way. A connection type authenticated by IAM alone holds no credential to store.
pub fn takes_stored_credentials(authentication_types: &[&str]) -> bool {
    authentication_types.iter().any(|kind| {
        [
            AUTHENTICATION_TYPE_BASIC,
            AUTHENTICATION_TYPE_OAUTH2,
            AUTHENTICATION_TYPE_CUSTOM,
        ]
        .contains(kind)
    })
}

/// How a connection that supports these authentication types supplies its credentials,
/// keyed by the members of the modelled `AuthenticationConfigurationInput` and the
/// structures beneath it, or `None` for a type that takes no credentials at all.
///
/// The descriptors reported are exactly the ones the supported types call for: the
/// authentication type itself admits those types and nothing else, and each kind's own
/// properties are reported only where that kind is one of them.
///
/// `profile` is the CONNECTOR's own catalog, where the service records one: the provider's
/// own authorization and token endpoints and the keys its credential map is keyed by are
/// published per connector, so two connectors reached the same way are reached through their
/// own providers rather than through one shared descriptor.
pub fn authentication_configuration(
    authentication_types: &[&str],
    family: ConnectionFamily,
    profile: Option<&ConnectorProfile>,
) -> Option<AuthConfiguration> {
    if authentication_types.is_empty() {
        return None;
    }
    let supports = |kind: &str| authentication_types.contains(&kind);

    // The authentication type's own descriptor is the one the service publishes for every
    // connection type, and each type it admits describes itself under the modelled
    // `AllowedValue$Description`.
    let mut authentication_type =
        required_input("AuthenticationType", AUTHENTICATION_TYPE_DESCRIPTION);

    authentication_type.allowed_values = Some(
        authentication_types
            .iter()
            .map(|kind| allowed_value(kind, Some(authentication_type_description(kind))))
            .collect(),
    );

    Some(AuthConfiguration {
        authentication_type: supplied_at_credential_phase(authentication_type),
        secret_arn: takes_stored_credentials(authentication_types).then(secret_arn_property),
        o_auth2_properties: supports(AUTHENTICATION_TYPE_OAUTH2)
            .then(|| at_credential_phase(oauth2_properties(profile))),
        basic_authentication_properties: supports(AUTHENTICATION_TYPE_BASIC)
            .then(|| at_credential_phase(basic_authentication_properties(family))),
        custom_authentication_properties: supports(AUTHENTICATION_TYPE_CUSTOM)
            .then(|| at_credential_phase(custom_authentication_properties(profile))),
        __type: Some(AUTH_CONFIGURATION_TYPE_TAG.to_string()),
    })
}

/// The descriptor of the Secrets Manager secret a connection's credentials may be held in
/// instead of on the connection itself: the one property of the configuration whose value
/// has a FORM, so it is the one that carries a validation.
fn secret_arn_property() -> Property {
    let mut property = supplied_at_credential_phase(labelled(
        optional_input("SecretArn", SECRET_ARN_DESCRIPTION),
        SECRET_ARN_DISPLAY_NAME,
    ));
    property.validations = Some(vec![regex_validation(
        SECRET_ARN_PATTERN,
        ARN_VALIDATION_DESCRIPTION,
    )]);
    property
}

/// The validation the catalog publishes for a value that has a FORM: the kind of check it is,
/// the pattern the value is matched against, and what that pattern requires of the value.
/// Every published form of this document is built here, so a client compiles the same kind of
/// check whichever property it came from.
#[must_use]
pub fn regex_validation(pattern: &str, description: &str) -> Validation {
    Validation {
        validation_type: Some(VALIDATION_TYPE_REGEX.to_string()),
        patterns: Some(vec![pattern.to_string()]),
        description: Some(description.to_string()),
    }
}

/// What the `SecretArn` property IS, as the catalog publishes the descriptor: the secret of
/// this cloud the credentials are chosen from, and why a caller would rather name one than
/// write the credentials onto the connection.
const SECRET_ARN_DESCRIPTION: &str = "Choose a secret from AWS Secrets Manager. AWS secrets \
                                      eliminate hardcoding sensitive information.";

/// The label of the `SecretArn` property: what the value IS rather than the words of its
/// own name — the ARN of the Secrets Manager secret the connection's credentials are held in.
const SECRET_ARN_DISPLAY_NAME: &str = "AWS Secret Manager ARN";

/// What the `SecretArn` validation requires of the value: an ARN, which is the form every
/// ARN-valued property of this surface is written in — one requirement for every such
/// property, the role a connection is reached as included ([`role_arn_property`]).
const ARN_VALIDATION_DESCRIPTION: &str = "Entry must be in IAM ARN format.";

/// The pattern the catalog publishes for a `SecretArn`: the ARN of a Secrets Manager secret
/// in any partition the catalog admits, whose account field may be empty or an account id,
/// and whose resource field is the secret's name followed by the suffix Secrets Manager
/// appends to it and by whatever stage or version the caller addressed.
const SECRET_ARN_PATTERN: &str = r"^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:[\w\d-]*:\d{0,12}:secret:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$";

/// What the `AuthenticationType` property of a connection type IS, as the service publishes
/// the descriptor: one sentence, the same for every connection type, because the property is
/// the same property — which type of authentication a connection of it is created with.
const AUTHENTICATION_TYPE_DESCRIPTION: &str = "Authentication type to connect to data source.";

/// How one admitted authentication type describes itself in the `AllowedValues` of the
/// `AuthenticationType` property: the value, followed by what it is — authentication. The
/// description is composed from the VALUE, so a value the model adds later describes itself
/// the same way the four it declares today do.
fn authentication_type_description(kind: &str) -> String {
    format!("{kind} Authentication")
}

/// What the compute environment named here is, as its configuration describes it.
fn compute_environment_description(environment: &str) -> &'static str {
    match environment {
        COMPUTE_ENVIRONMENT_SPARK => {
            "The Glue Spark runtime, which reads and writes this connection's data source from a \
             Spark ETL job."
        }
        COMPUTE_ENVIRONMENT_PYTHON => {
            "The Glue Python shell runtime, which reads and writes this connection's data source \
             from a Python script."
        }
        COMPUTE_ENVIRONMENT_ATHENA => {
            "The Athena runtime, which queries this connection's data source through a federated \
             catalog."
        }
        // Every value here comes from a family's own list, so no other environment can
        // reach this; a value the model adds later is described as nothing in particular
        // rather than as one of the three above.
        _ => "A compute environment that reads and writes this connection's data source.",
    }
}

/// The OAuth2 configuration of a connection type that authenticates that way, keyed by the
/// members of the modelled `OAuth2PropertiesInput`, `OAuth2ClientApplication`,
/// `AuthorizationCodeProperties` and `OAuth2Credentials` — the properties a create of an
/// OAuth2 connection sets — beside the two the service itself supplies for the
/// authorization-code leg: the URL the user is sent to, and the scope the access token is
/// asked for.
///
/// A property only ONE grant calls for is required CONDITIONALLY — of a create that states
/// that grant and of no other — so the descriptor states the grants it is required for
/// ([`required_for_grants`]) rather than being reported required of every create of the type.
fn oauth2_properties(profile: Option<&ConnectorProfile>) -> HashMap<String, Property> {
    // An address of the provider's own authorization server, as the connector publishes it.
    //
    // Where the connector's catalog ENUMERATES the addresses — one per environment of the
    // product, or one per version of the provider's API — the SERVICE is what supplies the
    // address and the caller only picks one of them, so the descriptor is reported as a value
    // the service supplies, read in the authentication exchange, and the values it admits are
    // the published ones with the environment each of them names as its label. Where the
    // catalog enumerates none the address is the TENANT's own, so the caller states it when
    // the connection is created and its value takes the form such an address is written in;
    // `due_of_every_create` is whether the connection can be authorized at all without it,
    // which is what makes such an address required rather than conditional.
    let endpoint = |name: &str,
                    description: &str,
                    published: &[PublishedValue],
                    due_of_every_create: bool| {
        let Some(default) = published.first() else {
            let stated = property(
                name,
                description,
                due_of_every_create,
                PROPERTY_TYPE_USER_INPUT,
            );
            return url_valued(supplied_at(stated, PHASE_CONNECTION_CREATION));
        };
        let mut endpoint = supplied_at(
            read_only_property(name, description),
            PHASE_AUTHENTICATION,
        );
        endpoint.allowed_values = Some(published.iter().map(published_allowed_value).collect());
        endpoint.default_value = Some(default.value.to_string());
        endpoint
    };
    let token_urls = profile.map_or(&[][..], |profile| profile.token_urls);
    let authorization_code_urls = profile.map_or(&[][..], |profile| profile.authorization_code_urls);
    // The scopes the connector asks its token for, where the catalog records them: the value
    // the service supplies for the type, which is what makes the scope a property the caller
    // reads rather than one it states.
    let mut scope = required_for_grants(
        labelled(
            read_only_property("Scope", SCOPE_DESCRIPTION),
            OAUTH_SCOPES_DISPLAY_NAME,
        ),
        &[OAUTH2_GRANT_AUTHORIZATION_CODE],
    );
    scope.default_value = profile
        .and_then(|profile| profile.scope)
        .map(ToString::to_string);

    property_map(vec![
        defaulting(
            allowing(
                required_input(
                    "OAuth2GrantType",
                    "The OAuth2 grant the access token is obtained by.",
                ),
                // The modelled `OAuth2GrantType` values.
                &[
                    OAUTH2_GRANT_AUTHORIZATION_CODE,
                    "CLIENT_CREDENTIALS",
                    "JWT_BEARER",
                    "REFRESH_TOKEN",
                ],
            ),
            OAUTH2_GRANT_AUTHORIZATION_CODE,
        ),
        // The token endpoint is the PROVIDER's: the connector publishes the addresses of it
        // and the caller reads one, except where the address belongs to the caller's own
        // tenant of the product, which only the caller knows — and then no token can be
        // obtained without it, so every create of such a connection states it.
        endpoint("TokenUrl", TOKEN_URL_DESCRIPTION, token_urls, true),
        // The authorization endpoint is the one the USER is sent to, under the same rule; a
        // create of the grant whose leg sends them there is the one it is due of, so it is
        // conditional rather than required of every create even where the caller states it.
        required_for_grants(
            endpoint(
                "AuthorizationCodeUrl",
                AUTHORIZATION_CODE_URL_DESCRIPTION,
                authorization_code_urls,
                false,
            ),
            &[OAUTH2_GRANT_AUTHORIZATION_CODE],
        ),
        // The code itself is a value the CALLER carries back from the authorization server
        // and states on the create, and the catalog describes it by what it is: a property
        // the caller supplies, and not one of the credentials the connection holds (those
        // are the client application's secret and the token obtained with the code).
        required_for_grants(
            optional_input("AuthorizationCode", AUTHORIZATION_CODE_DESCRIPTION),
            &[OAUTH2_GRANT_AUTHORIZATION_CODE],
        ),
        optional_input(
            "RedirectUri",
            "The URI the authorization server returns the user to with the authorization code, \
             used again when that code is exchanged for an access token.",
        ),
        // The scopes a token is asked for are the ones the CONNECTOR asks for: the service
        // publishes them for the type and the caller reads them, so the property is reported
        // as one the service supplies, at the phase it is supplied at.
        scope,
        // The client application the CALLER manages: its id and its secret are due of a
        // create that states the authorization-code grant and does not authorize through the
        // client application this service registered, so each states that pair of cases as
        // its condition rather than being reported required of every create.
        required_for_caller_managed_client_application(optional_input(
            "UserManagedClientApplicationClientId",
            USER_MANAGED_CLIENT_ID_DESCRIPTION,
        )),
        required_for_caller_managed_client_application(optional_secret(
            "UserManagedClientApplicationClientSecret",
            USER_MANAGED_CLIENT_SECRET_DESCRIPTION,
        )),
        // The client application THIS SERVICE registered with the provider: the reference to
        // it is stated on the create, by a create that authorizes through it.
        required_for_service_managed_client_application(supplied_at(
            read_only_property(
                "AWSManagedClientApplicationReference",
                AWS_MANAGED_CLIENT_REFERENCE_DESCRIPTION,
            ),
            PHASE_CONNECTION_CREATION,
        )),
        // The keys a CREATE states each OAuth2 value under, which are values of the modelled
        // `ConnectionPropertyKey` enum rather than members of the OAuth2 structures: the
        // configuration publishes a descriptor per key a create of an OAuth2 connection may
        // send, beside the structural descriptor of the same value, so a client collecting
        // the create's properties finds every one of them here.
        //
        // Which client application a connection is authorized through is chosen in the
        // authorization exchange itself, so the choice is reported at that phase, and it is
        // the authorization-code grant's leg that has one to make.
        required_for_grants(
            supplied_at(
                allowing(
                    defaulting(
                        optional_input(
                            "UseAWSManagedClientApplication",
                            USE_AWS_MANAGED_CLIENT_APPLICATION_DESCRIPTION,
                        ),
                        "true",
                    ),
                    &BOOLEAN_VALUES,
                ),
                PHASE_AUTHENTICATION,
            ),
            &[OAUTH2_GRANT_AUTHORIZATION_CODE],
        ),
        read_only_property(
            "AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID",
            AWS_MANAGED_CLIENT_ID_DESCRIPTION,
        ),
        required_for_caller_managed_client_application(labelled(
            optional_secret(
                "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
                USER_MANAGED_CLIENT_SECRET_DESCRIPTION,
            ),
            USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME,
        )),
        // The scopes a create states for the token, which the authorization exchange asks
        // the provider for: the same value the structural `Scope` descriptor publishes, and
        // asked for at the same phase, but stated by the caller and stated of every create of
        // an OAuth2 connection.
        supplied_at(
            labelled(
                required_input("OAuthScopes", OAUTH_SCOPES_DESCRIPTION),
                OAUTH_SCOPES_CREATE_DISPLAY_NAME,
            ),
            PHASE_AUTHENTICATION,
        ),
        // What the provider's authorization server prompts the user for is published by the
        // connector and read by the caller, in the same exchange the user is sent through.
        required_for_grants(
            supplied_at(
                read_only_property("Prompt", PROMPT_DESCRIPTION),
                PHASE_AUTHENTICATION,
            ),
            &[OAUTH2_GRANT_AUTHORIZATION_CODE],
        ),
        optional_secret("ACCESS_TOKEN", ACCESS_TOKEN_DESCRIPTION),
        required_for_grants(
            optional_secret("REFRESH_TOKEN", REFRESH_TOKEN_DESCRIPTION),
            &["REFRESH_TOKEN"],
        ),
        required_for_grants(
            optional_secret("JWT_TOKEN", JWT_TOKEN_DESCRIPTION),
            &["JWT_BEARER"],
        ),
    ])
}

/// What each member of the OAuth2 configuration IS, as the catalog publishes the descriptor:
/// the model's own account of the member whose value the descriptor states
/// (`smithy_query(query="shape", shape="OAuth2Properties,OAuth2ClientApplication,OAuth2Credentials")`),
/// so the prose a client renders beside a field and the prose the API documents for the value
/// that field fills cannot disagree. A key a CREATE states one of these values under carries
/// the account of the member it states, because the two name one value.
const TOKEN_URL_DESCRIPTION: &str =
    "The URL of the provider's authentication server, where a token is obtained.";

/// See [`TOKEN_URL_DESCRIPTION`]: the authorization server's own endpoint, which the
/// authorization-code grant's first leg sends the user to.
const AUTHORIZATION_CODE_URL_DESCRIPTION: &str =
    "The URL of the provider's authorization server the user is sent to, to issue an \
     authorization code for the AUTHORIZATION_CODE grant.";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2ClientApplication$UserManagedClientApplicationClientId`.
const USER_MANAGED_CLIENT_ID_DESCRIPTION: &str =
    "The client application clientID if the ClientAppType is USER_MANAGED.";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2Credentials$UserManagedClientApplicationClientSecret`.
const USER_MANAGED_CLIENT_SECRET_DESCRIPTION: &str =
    "The client application client secret if the client application is user managed.";

/// The label the catalog publishes the caller's own client secret under, for the key a create
/// states it under: what the value IS, shorter than the key spells it.
const USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME: &str = "User Managed Client Secret";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2ClientApplication$AWSManagedClientApplicationReference`.
const AWS_MANAGED_CLIENT_REFERENCE_DESCRIPTION: &str =
    "The reference to the SaaS-side client app that is Amazon Web Services managed.";

/// See [`TOKEN_URL_DESCRIPTION`]: the client id of that same client app, which is the one the
/// connection is authorized through when the caller manages none of its own.
const AWS_MANAGED_CLIENT_ID_DESCRIPTION: &str =
    "The client application clientID if the ClientAppType is AWS_MANAGED.";

/// See [`TOKEN_URL_DESCRIPTION`]; the member the choice states is
/// `OAuth2Properties$OAuth2ClientApplication`, "the client application type".
const USE_AWS_MANAGED_CLIENT_APPLICATION_DESCRIPTION: &str =
    "The client application type. For example, AWS_MANAGED or USER_MANAGED.";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2Credentials$AccessToken`.
const ACCESS_TOKEN_DESCRIPTION: &str =
    "The access token used when the authentication type is OAuth2.";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2Credentials$RefreshToken`.
const REFRESH_TOKEN_DESCRIPTION: &str =
    "The refresh token used when the authentication type is OAuth2.";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2Credentials$JwtToken`.
const JWT_TOKEN_DESCRIPTION: &str =
    "The JSON Web Token (JWT) used when the authentication type is OAuth2.";

/// What the `Prompt` property IS, as the catalog publishes the descriptor: what the
/// provider's authorization server asks the user for when the user is sent to it, which the
/// connector publishes and the caller reads.
const PROMPT_DESCRIPTION: &str =
    "The prompt the provider's authorization server shows the user when the user is sent to \
     it to issue an authorization code.";

/// What the scopes a CREATE states for the token are, as the catalog publishes the
/// descriptor: the access the token is asked for, stated by the caller rather than read off
/// the connector's own published list ([`SCOPE_DESCRIPTION`], which is the same access).
const OAUTH_SCOPES_DESCRIPTION: &str = "The OAuth2 scopes the access token is requested for.";

/// The label the catalog publishes the scopes of the OAuth2 structure under: what the value
/// IS — the scopes an OAuth2 authorization asks for — rather than the words of the member's
/// own name.
const OAUTH_SCOPES_DISPLAY_NAME: &str = "OAuth Scopes";

/// The label the catalog publishes the scopes a CREATE states under; see
/// [`OAUTH_SCOPES_DISPLAY_NAME`].
const OAUTH_SCOPES_CREATE_DISPLAY_NAME: &str = "OAuth2 Scopes";

/// What the scopes of an OAuth2 connection ARE, as the catalog publishes the descriptor: the
/// access the token is asked for, named the way the PROVIDER names it. The same account
/// wherever the configuration reports the scopes — as the member of the OAuth2 structure and
/// as the key a create states them under — because both name one value.
const SCOPE_DESCRIPTION: &str =
    "The scopes the access token is requested with, as the provider names them.";

/// The basic-authentication configuration of a family that authenticates that way: the user
/// name and the password a connection of it is created with, keyed by the values of the
/// modelled `ConnectionPropertyKey` enum a create states them under ([`USERNAME_PROPERTY`]
/// and [`PASSWORD_PROPERTY`]) rather than by the member names of the credential structure
/// that carries them.
///
/// Both are halves of ONE credential (`BasicAuthenticationCredentials`), so each is reported
/// as a secret and as NOTHING else: these are the keys a create states the credential itself
/// under, where the alternative of naming a secret that holds it is its own property of the
/// configuration ([`secret_arn_property`]) rather than a second type on these two — so
/// neither carries the modelled `SECRET_OR_USER_INPUT`, which is the type of a property that
/// is EITHER a credential or a plain value ([`secret_property`]).
///
/// Where the source is reached by REST requests the connector writes, each is reported with
/// the place in such a request it is sent in and the key it is sent under there
/// ([`ConnectionFamily::reached_by_rest_requests`]); a store reached by a driver of this
/// service's own writes no request for a property to sit in, so for one of those neither is
/// reported.
fn basic_authentication_properties(family: ConnectionFamily) -> HashMap<String, Property> {
    property_map(
        [
            (USERNAME_PROPERTY, "The username to connect to the data source."),
            (PASSWORD_PROPERTY, "The password to connect to the data source."),
        ]
        .into_iter()
        .map(|(name, description)| {
            let mut credential = property(name, description, true, PROPERTY_TYPE_SECRET);
            if family.reached_by_rest_requests() {
                credential.key_override = Some(name.to_lowercase());
                credential.property_location = Some(PROPERTY_LOCATION_HEADER.to_string());
            }
            credential
        })
        .collect(),
    )
}

/// The key a create states the user name of a basic credential under: the value of the
/// modelled `ConnectionPropertyKey` enum for it, which is the key the credential descriptor
/// is reported under too, so the key a create sends the value under and the key the
/// descriptor is addressed by cannot disagree.
pub const USERNAME_PROPERTY: &str = "USERNAME";

/// The key a create states the password of a basic credential under; see
/// [`USERNAME_PROPERTY`].
pub const PASSWORD_PROPERTY: &str = "PASSWORD";

/// Where a property of a REST-reached connector travels in the request it writes: the
/// request HEADER, one of the modelled `PropertyLocation` values
/// ([`crate::ops::types::PROPERTY_LOCATION_VALUES`]), which is where HTTP credentials are
/// carried.
const PROPERTY_LOCATION_HEADER: &str = "HEADER";

/// The custom-authentication configuration of a connector that authenticates that way: the
/// credentials the CONNECTOR ITSELF defines the keys of
/// (`AuthenticationConfigurationInput$CustomAuthenticationCredentials`), so the properties
/// reported are those keys — one descriptor per credential that connector's own catalog
/// records, keyed as a create states it.
///
/// A connector whose own credential keys the catalog records nothing of reports the
/// credential MAP itself instead, because the one thing known about such a connector is that
/// its credentials are keyed by keys it defines. That is also what a type an account
/// REGISTERED reports when its registration declared no authentication parameters.
fn custom_authentication_properties(
    profile: Option<&ConnectorProfile>,
) -> HashMap<String, Property> {
    let credentials: Vec<Property> = profile
        .map(|profile| {
            let documentation_url = connection_properties_section_url(profile.connection_type);
            profile
                .credentials
                .iter()
                .map(|credential| credential.property(&documentation_url))
                .collect()
        })
        .unwrap_or_default();
    if credentials.is_empty() {
        return property_map(vec![secret_property(
            "CustomAuthenticationCredentials",
            "The credentials the connector itself defines the keys of.",
        )]);
    }
    property_map(credentials)
}

/// A property the caller must supply.
fn required_input(name: &str, description: &str) -> Property {
    property(name, description, true, PROPERTY_TYPE_USER_INPUT)
}

/// A property the caller may supply.
fn optional_input(name: &str, description: &str) -> Property {
    property(name, description, false, PROPERTY_TYPE_USER_INPUT)
}

/// A credential: required, and supplied as a SECRET and as nothing else.
///
/// The place a credential may be held INSTEAD of on the connection — the Secrets Manager
/// secret the connection names — is its own property of the configuration
/// ([`secret_arn_property`]) and not a second type on the credential itself, so a credential
/// descriptor carries [`PROPERTY_TYPE_SECRET`] alone and never the modelled
/// `SECRET_OR_USER_INPUT`, which is the type of a property that is EITHER a credential or a
/// plain value — what a REGISTERED connector's declaration may state of one of its own
/// properties, and what no credential of a connector the service ships is.
fn secret_property(name: &str, description: &str) -> Property {
    property(name, description, true, PROPERTY_TYPE_SECRET)
}

/// The same credential, where supplying it is conditional rather than required: the caller
/// supplies it only for the grant or the client application it belongs to.
fn optional_secret(name: &str, description: &str) -> Property {
    let mut property = secret_property(name, description);
    property.required = false;
    property
}

/// A property the SERVICE supplies and the caller only reads
/// ([`PROPERTY_TYPE_READ_ONLY`]).
fn read_only_property(name: &str, description: &str) -> Property {
    property(name, description, false, PROPERTY_TYPE_READ_ONLY)
}

/// The same property under the label the catalog PUBLISHES for it, where that label names
/// what the value is rather than the words of the property's own name ([`display_label`],
/// which is the label of every property the catalog publishes no other for).
fn labelled(mut property: Property, label: &str) -> Property {
    property.display_name = Some(label.to_string());
    property
}

/// The key a create names the role a connection reaches its source as under: the value of
/// the modelled `ConnectionPropertyKey` enum for a role, which is the key every connection
/// of this surface names one under.
pub const ROLE_ARN_PROPERTY: &str = "ROLE_ARN";

/// The descriptor of that role, as the catalog publishes it: a property the caller may
/// supply, since a connection naming none is reached as the role of the job that uses it.
/// One descriptor for the one key, so a connector the service ships and a type an account
/// registered describe the role the same way.
#[must_use]
pub fn role_arn_property() -> Property {
    let mut role = labelled(
        optional_input(ROLE_ARN_PROPERTY, ROLE_ARN_DESCRIPTION),
        ROLE_ARN_DISPLAY_NAME,
    );
    // The value is an ARN, which is a FORM, so the descriptor states it the way the secret's
    // own descriptor states the form of a secret ARN ([`secret_arn_property`]).
    role.validations = Some(vec![regex_validation(
        ROLE_ARN_PATTERN,
        ARN_VALIDATION_DESCRIPTION,
    )]);
    role
}

/// The pattern the catalog publishes for a role: the ARN of an IAM resource of the account,
/// in any partition the catalog admits, whose region and account fields may be empty or
/// stated, followed by the resource type and the path and name the resource was created under
/// — the same form the catalog states every ARN-valued property of this document in
/// ([`SECRET_ARN_PATTERN`]), so a role carrying a path or a stated region field is admitted
/// rather than refused.
const ROLE_ARN_PATTERN: &str =
    r"^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):iam:[\w\d-]*:\d{0,12}:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$";

/// What the role property IS, as the catalog publishes the descriptor: the role of the
/// caller's own account the service reaches the source, the secret holding its credentials
/// and the placement of the connection as.
const ROLE_ARN_DESCRIPTION: &str = "Specify an IAM role from your account that will be used \
                                    to access AWS Secret Manager and assign IP if VPC is \
                                    specified.";

/// The label of the role property: the kind of role it names.
const ROLE_ARN_DISPLAY_NAME: &str = "IAM service role";

/// The key a Spark script names the entity it reads or writes under, and the descriptor's
/// own name.
const ENTITY_NAME_OPTION: &str = "ENTITY_NAME";

/// What the entity option IS, as the catalog publishes the descriptor: the entity of the
/// source a job works on, which the caller picks from the ones the source holds.
const ENTITY_NAME_DESCRIPTION: &str = "Select your datastore entity";

/// The key a create of a connection of a REST-reached type states its BASE URL under: one
/// key for every such type, whatever the registration called its declaration, because the
/// declaration is the member `ConnectionPropertiesConfiguration$Url`.
pub const BASE_URL_PROPERTY: &str = "URL";

/// What the base URL property IS, as the catalog publishes the descriptor: the base address a
/// connection of a REST-reached type is created with. A declaration states no prose of its own
/// (`ConnectorProperty` has no such member), so the prose is the catalog's published text for
/// the key and not a sentence composed about the declaration.
const BASE_URL_DESCRIPTION: &str = "baseUrl to be used for connecting to the REST Connection \
                                    type.";

/// What a validation of an ADDRESS requires of the value: a URL, stated the way the catalog
/// states the form of an ARN-valued property ([`ARN_VALIDATION_DESCRIPTION`]). One
/// requirement for every address-valued property of this document — the base URL of a
/// REST-reached type ([`published_base_url`]) and an endpoint of a provider's own
/// authorization server the caller supplies ([`url_valued`]).
const URL_VALIDATION_DESCRIPTION: &str = "Entry must be in valid url format";

/// The pattern the base URL is matched against, as the catalog publishes it: the address of an
/// endpoint reached over HTTPS — which is what a REST source's API is reached over — whose
/// authority carries no embedded credentials, whose host is written as labels with an optional
/// top-level domain, whose port, where it states one, is one of the ports an HTTPS endpoint is
/// served on, and whose host, path, query and fragment may carry the `{placeholder}` a
/// connector's own template fills in. No part of the address may carry a carriage return or a
/// line feed, written out or percent-encoded, so a value cannot smuggle a second request line
/// into the address.
///
/// RECORDED catalog text — fixed per property, with no request- or state-derived part: this is
/// the published form a caller compiles to validate a connection's base URL before creating
/// one, so it is the service's own expression and not an expression of equivalent intent.
/// Source: the recorded `DescribeConnectionType` answer for a REST-reached type, whose
/// `ConnectionProperties.URL` validation publishes this pattern. Written in parts for reading;
/// the published value is their concatenation.
const BASE_URL_PATTERN: &str = concat!(
    // Reached over HTTPS and nothing else.
    r"^https:\/\/",
    // No credentials embedded in the authority, which is what an `@` before the path, the
    // query or the fragment would be.
    r"(?![^\n\r?#]*@)",
    // No carriage return or line feed anywhere in the address, written out or
    // percent-encoded.
    r"(?!.*(?:\r|\n|%0[dD]|%0[aA]))",
    // The host, written as labels: each either a DNS label or a template placeholder.
    r"(?:(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})\.)*",
    r"(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})",
    // Its top-level domain, where it states one: a domain, an internationalised one, or a
    // placeholder.
    r"(?:\.(?:[A-Za-z]{2,63}|[Xx][Nn]--[A-Za-z0-9-]{2,59}|\{[A-Za-z_][A-Za-z0-9_]*\}))?",
    // The port, where it states one: one of the ports an HTTPS endpoint is served on.
    r"(?::(?:443|8443|9443))?",
    // The path, the query and the fragment, each over its own character set.
    r"(?:\/[A-Za-z0-9._~!$&'()*+,;=:@%\-\/{}]*)?",
    r"(?:\?[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?",
    r"(?:#[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?$",
);

/// The base URL descriptor of a REST-reached type, carrying the published key, prose and
/// value form over `declared` — the declaration a registration stated, which says whether the
/// value is required, how it is supplied, the key it is sent under, the values it admits and,
/// as its own `Name`, the label the property is rendered under (`ConnectorProperty$KeyOverride`
/// is the key to send the property under "if different from the display name", so the name a
/// declaration gives a property IS its display name). The catalog publishes the key a create
/// states the value under, what the value is and the form it takes; the registration states
/// the rest.
#[must_use]
pub fn published_base_url(declared: Property) -> Property {
    let declared_name = declared.name.clone();
    Property {
        name: BASE_URL_PROPERTY.to_string(),
        description: BASE_URL_DESCRIPTION.to_string(),
        display_name: Some(declared_name),
        validations: Some(vec![regex_validation(
            BASE_URL_PATTERN,
            URL_VALIDATION_DESCRIPTION,
        )]),
        ..declared
    }
}

/// The `JDBC_ENFORCE_SSL` property, which both JDBC-reached families carry.
fn enforce_ssl_property() -> Property {
    allowing(
        defaulting(
            optional_input(
                "JDBC_ENFORCE_SSL",
                "Whether the JDBC connection to the data store is encrypted.",
            ),
            "false",
        ),
        &["true", "false"],
    )
}

/// One property of a connection type.
///
/// `PropertyType` and `PropertyTypes` are the same statement in two members: the list is
/// what the model binds, and the single-valued member names its PRIMARY entry — so the
/// primary is taken from the list here rather than stated twice. `DisplayName` is the label
/// of the property's own name ([`display_label`]), so the key a request sends the value
/// under and the label a console renders cannot name different properties. `DataType` is
/// the type of the VALUE, which is text unless the property admits the boolean literals
/// alone ([`allowing`]). `Validations` is the empty list for a property constrained by
/// nothing beyond its type and its allowed values, and `Phase` is reported only for a
/// property of the connection's own configuration ([`created_with`]).
fn property(name: &str, description: &str, required: bool, property_type: &str) -> Property {
    Property {
        name: name.to_string(),
        description: description.to_string(),
        required,
        default_value: None,
        property_types: vec![property_type.to_string()],
        allowed_values: None,
        data_operation_scopes: None,
        key_override: None,
        property_location: None,
        property_type: Some(property_type.to_string()),
        display_name: Some(display_label(name)),
        data_type: Some(DATA_TYPE_STRING.to_string()),
        phase: None,
        // The position a property is presented at and the page its value is documented on
        // are published per property by the connector's own catalog ([`ordered`],
        // [`documented`]), so a property no catalog records either for carries neither.
        order: None,
        documentation_url: None,
        validations: Some(Vec::new()),
        // Requiredness is stated once for a property that is simply required or not;
        // a condition is reported only where one decides it ([`required_for_grants`]).
        conditionally_required: None,
        __type: Some(PROPERTY_TYPE_TAG.to_string()),
    }
}

/// The human-readable LABEL of the property or value named `name`: the name's own words,
/// each rendered as a word, where a word is a run between the underscores an upper-case name
/// is written with and the capitals a camel-cased one is. A word already written as a word
/// is kept as written; one the name spells in CAPITALS is rendered as a word, unless it is
/// no longer than [`MAX_ABBREVIATION`], which makes it an abbreviation and keeps it.
///
/// Composed from the name, so no label has to be recorded beside it and a property the
/// catalog adds later is labelled the same way every one of them is.
#[must_use]
pub fn display_label(name: &str) -> String {
    let labelled: Vec<String> = name_words(name).iter().map(|word| label_of(word)).collect();
    labelled.join(" ")
}

/// The words of `name`: the underscore-, hyphen- and space-separated parts of it, each split
/// again where a capital follows a lower-case letter, which is where one word of a
/// camel-cased name ends and the next begins.
fn name_words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for part in name.split(['_', '-', ' ']).filter(|part| !part.is_empty()) {
        let mut word = String::new();
        for character in part.chars() {
            if character.is_uppercase() && word.chars().any(char::is_lowercase) {
                words.push(std::mem::take(&mut word));
            }
            word.push(character);
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    words
}

/// One word of a name, as a label renders it ([`display_label`]).
fn label_of(word: &str) -> String {
    // A word the surface writes as an ABBREVIATION is rendered as that abbreviation, however
    // the name spells it: `AuthorizationCodeUrl` and `AUTHORIZATION_CODE_URL` name the same
    // property, so they cannot be labelled differently.
    if let Some(abbreviation) = ABBREVIATIONS
        .iter()
        .find(|abbreviation| word.eq_ignore_ascii_case(abbreviation))
    {
        return (*abbreviation).to_string();
    }
    // A word carrying a lower-case letter is already written as a word.
    if word.chars().any(char::is_lowercase) || word.chars().count() <= MAX_ABBREVIATION {
        return word.to_string();
    }
    let mut characters = word.chars();
    match characters.next() {
        Some(first) => first.to_string() + &characters.as_str().to_lowercase(),
        None => String::new(),
    }
}

/// The abbreviations this surface's property names are written with, which a label renders in
/// the capitals the abbreviation is written in whether the name spells it in capitals
/// (`SECRET_ARN`) or camel-cases it (`SecretArn`).
const ABBREVIATIONS: &[&str] = &["URL", "URI", "ARN", "ID", "SSL", "API", "AWS", "IAM", "VPC"];

/// The longest word a label keeps the capitals of ([`display_label`]): the width of the
/// abbreviations this surface's names are written with — `URL`, `ARN`, `SSL`, `ID`.
const MAX_ABBREVIATION: usize = 3;

/// The same property, stated when the CONNECTION is created: the phase a property of the
/// connection's own configuration is supplied at ([`PHASE_CONNECTION_CREATION`]).
#[must_use]
pub fn created_with(mut property: Property) -> Property {
    property.phase = Some(PHASE_CONNECTION_CREATION.to_string());
    property
}

/// The same property of an authentication configuration, stated at the phase its value is
/// SUPPLIED at, where the descriptor does not state that phase ITSELF.
///
/// A descriptor the connector's own catalog records a phase for keeps it
/// ([`supplied_at`]): which phase a value is due at is recorded per member, because a member
/// the authorization exchange itself consumes is due before the connection exists whoever
/// supplies it. For every other descriptor the phase follows who supplies the value: one the
/// service itself supplies and the caller only reads ([`PROPERTY_TYPE_READ_ONLY`]) takes its
/// value in the authentication exchange, so it is reported at [`PHASE_AUTHENTICATION`], while
/// one the caller states is stated when the connection is created
/// ([`PHASE_CONNECTION_CREATION`]).
///
/// One rule for every credential descriptor of the document, whichever kind of type carries
/// it: a connector the service ships and one an account registered describe the same
/// property at the same phase, because the phase is a property of how the value is supplied
/// and not of which catalog the type came from.
#[must_use]
pub fn supplied_at_credential_phase(mut property: Property) -> Property {
    if property.phase.is_some() {
        return property;
    }
    let supplied_by_the_service =
        property.property_type.as_deref() == Some(PROPERTY_TYPE_READ_ONLY);
    property.phase = Some(if supplied_by_the_service {
        PHASE_AUTHENTICATION.to_string()
    } else {
        PHASE_CONNECTION_CREATION.to_string()
    });
    property
}

/// The same property, supplied at the phase the catalog records for THIS member — the phase
/// stated per member, over the one that follows who supplies the value
/// ([`supplied_at_credential_phase`]).
#[must_use]
pub fn supplied_at(mut property: Property, phase: &str) -> Property {
    property.phase = Some(phase.to_string());
    property
}

/// The same property, whose value is an ADDRESS: the form such a value is written in, as the
/// model declares it for the one address of this configuration it binds
/// (`OAuth2Properties$TokenUrl`, `@pattern`), published as the pattern a client validates the
/// value against before sending it.
#[must_use]
pub fn url_valued(mut property: Property) -> Property {
    property.validations = Some(vec![regex_validation(
        ENDPOINT_URL_PATTERN,
        URL_VALIDATION_DESCRIPTION,
    )]);
    property
}

/// The form an address of a provider's own authorization server is written in: the pattern
/// the model declares for `OAuth2Properties$TokenUrl`
/// (`smithy_query(query="shape", shape="OAuth2Properties")`), which is the one address of
/// this configuration the model binds and so the form every such address takes.
const ENDPOINT_URL_PATTERN: &str =
    r"^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$";

/// The same property, presented at the position `order` of the map it is published in, as
/// the connector's own catalog records that position.
#[must_use]
pub fn ordered(mut property: Property, order: i32) -> Property {
    property.order = Some(order);
    property
}

/// The same property, documented on the page the connector's own catalog records for it.
#[must_use]
pub fn documented(mut property: Property, documentation_url: &str) -> Property {
    property.documentation_url = Some(documentation_url.to_string());
    property
}

/// The same credential descriptors, each at the phase its own value is supplied at
/// ([`supplied_at_credential_phase`]).
#[must_use]
pub fn at_credential_phase(properties: HashMap<String, Property>) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|(key, property)| (key, supplied_at_credential_phase(property)))
        .collect()
}

/// The same property, required of the creates that state one of `grants` and of no other:
/// the catalog states a CONDITION per case the value has to be supplied in, each naming the
/// member that decides it ([`OAUTH2_GRANT_TYPE_CONDITION`]) and the value of that member the
/// case is, rather than reporting the property required of every create of the type.
#[must_use]
pub fn required_for_grants(mut property: Property, grants: &[&str]) -> Property {
    property.conditionally_required = Some(
        grants
            .iter()
            .map(|grant| {
                HashMap::from([(
                    OAUTH2_GRANT_TYPE_CONDITION.to_string(),
                    (*grant).to_string(),
                )])
            })
            .collect(),
    );
    property
}

/// The same property, required of a create that authorizes through the client application
/// the CALLER manages: one condition, naming the member that decides which client
/// application is used ([`CLIENT_APPLICATION_CONDITION`]) and the grant whose leg the client
/// application is presented in, because a create that authorizes through the application this
/// service registered supplies none of the caller's own.
#[must_use]
pub fn required_for_caller_managed_client_application(property: Property) -> Property {
    required_for_client_application(property, false)
}

/// The same property, required of a create that authorizes through the client application
/// THIS SERVICE registered with the provider; see
/// [`required_for_caller_managed_client_application`].
#[must_use]
pub fn required_for_service_managed_client_application(property: Property) -> Property {
    required_for_client_application(property, true)
}

/// The condition a client application's own property is required under: the client
/// application the create states, and the grant whose leg presents it.
fn required_for_client_application(mut property: Property, service_managed: bool) -> Property {
    property.conditionally_required = Some(vec![HashMap::from([
        (
            CLIENT_APPLICATION_CONDITION.to_string(),
            service_managed.to_string(),
        ),
        (
            OAUTH2_GRANT_TYPE_CONDITION.to_string(),
            OAUTH2_GRANT_AUTHORIZATION_CODE.to_string(),
        ),
    ])]);
    property
}

/// The member of the OAuth2 configuration a condition names the client application under:
/// the key a create states the choice between the client application this service registered
/// and the caller's own under.
const CLIENT_APPLICATION_CONDITION: &str = "UseAWSManagedClientApplication";

/// What the `AuthorizationCode` property IS, as the catalog publishes the descriptor: the
/// code itself, which is the whole of what the catalog states about it.
const AUTHORIZATION_CODE_DESCRIPTION: &str = "Authorization Code";

/// The same properties, each stated when the connection is created ([`created_with`]) —
/// except the ones the connector's own catalog records a phase for, which keep it: a create
/// property the authorization exchange itself consumes (the environment of the product a
/// connection authorizes against, the tenant the provider's authorization URL is built from)
/// is due before the connection exists, so it is published at that phase and not at the
/// create's.
#[must_use]
pub fn at_connection_creation(
    properties: HashMap<String, Property>,
) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|(key, property)| {
            if property.phase.is_some() {
                return (key, property);
            }
            (key, created_with(property))
        })
        .collect()
}

/// One value a property admits: the value, what it IS where the catalog states that, and
/// the label a console renders it under — the value AS WRITTEN, which is the only name an
/// admitted value has.
#[must_use]
pub fn allowed_value(value: &str, description: Option<String>) -> AllowedValue {
    AllowedValue {
        description,
        value: value.to_string(),
        display_name: Some(value.to_string()),
    }
}

/// The same property, with the values it admits. A property admitting the two boolean
/// literals and nothing else takes a BOOLEAN value, which is what its data type then says.
fn allowing(mut property: Property, values: &[&str]) -> Property {
    if values == BOOLEAN_VALUES {
        property.data_type = Some(DATA_TYPE_BOOLEAN.to_string());
    }
    property.allowed_values = Some(
        values
            .iter()
            .map(|value| allowed_value(value, None))
            .collect(),
    );
    property
}

/// The same property, with the value it takes when the caller sets none.
fn defaulting(mut property: Property, value: &str) -> Property {
    property.default_value = Some(value.to_string());
    property
}

/// The same property, narrowed to the data operations it applies to.
fn scoped(mut property: Property, operations: &[&str]) -> Property {
    property.data_operation_scopes =
        Some(operations.iter().map(|value| value.to_string()).collect());
    property
}

/// A properties map, keyed by each property's own name — which is how the create and the
/// script that read these maps address a property.
fn property_map(properties: Vec<Property>) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|property| (property.name.clone(), property))
        .collect()
}
