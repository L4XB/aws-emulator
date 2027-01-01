// SPDX-License-Identifier: CC0-1.0

//! What ONE CONNECTOR publishes about ONE of the COMPUTE ENVIRONMENTS it supports.
//!
//! A connector is reached from a compute environment through the driver that environment
//! loads for it, and a driver names its own settings: the options it takes, the keys it
//! addresses the connection's create properties by, the properties it takes under keys of its
//! OWN, and the create properties it takes under no key at all. None of that follows from the
//! way the source is reached — two engines reached over JDBC are queried through different
//! drivers in the same environment — so it is published PER CONNECTOR AND PER ENVIRONMENT,
//! which is what a row here records.
//!
//! A connector the catalog records no row for in some environment is configured there with
//! what its family publishes alone ([`ConnectionFamily::connection_options`] and
//! [`ConnectionFamily::property_name_overrides`]), exactly as a connector with no profile at
//! all is.

use super::*;

/// Everything ONE connector publishes about ONE compute environment it supports, over what
/// its family publishes for that environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvironmentProfile {
    /// The compute environment this row is the connector's own configuration of, a value of
    /// the modelled `ComputeEnvironment` enum.
    pub environment: &'static str,
    /// The connection's properties as THIS environment addresses them: the keys its own
    /// driver takes them under, which is what the environment's own property map reports
    /// (`DescribeConnectionTypeResponse$AthenaConnectionProperties` and its two siblings).
    pub connection_properties: &'static [PropertySpec],
    /// The options this environment's driver takes, over the ones the type publishes for
    /// every environment.
    pub connection_options: &'static [PropertySpec],
    /// The keys this environment addresses the CREATE's properties by, where they are not the
    /// keys the create states them under.
    pub property_name_overrides: &'static [(&'static str, &'static str)],
    /// The keys this environment's driver addresses the type's OPTIONS by, where they are not
    /// the keys a job states them under: the same rule the create's properties follow, for the
    /// options a script passes the source rather than the properties the connection carries.
    pub option_name_overrides: &'static [(&'static str, &'static str)],
    /// The create properties this environment does not take at all, because its own driver
    /// addresses them under no key of its own.
    pub property_exclusions: &'static [&'static str],
    /// The authentication types a connection reached from THIS environment may be created
    /// with, where the catalog records a set of its own for it: a driver that reaches the
    /// source one way alone supports the one type that way of reaching it takes, whatever
    /// else a connection of the type may be created with. The empty list for an environment
    /// the catalog records none for, which publishes the TYPE's own set instead
    /// ([`ConnectionTypeEntry::capabilities`]).
    pub supported_authentication_types: &'static [&'static str],
}

/// A row recording nothing yet about `environment`, which every row below states its own data
/// over.
const fn environment(environment: &'static str) -> EnvironmentProfile {
    EnvironmentProfile {
        environment,
        connection_properties: &[],
        connection_options: &[],
        property_name_overrides: &[],
        option_name_overrides: &[],
        property_exclusions: &[],
        supported_authentication_types: &[],
    }
}

impl EnvironmentProfile {
    /// The same row, whose environment takes the connection's properties under these keys.
    const fn properties(mut self, properties: &'static [PropertySpec]) -> Self {
        self.connection_properties = properties;
        self
    }

    /// The same row, whose environment's driver takes these options.
    const fn options(mut self, options: &'static [PropertySpec]) -> Self {
        self.connection_options = options;
        self
    }

    /// The same row, whose environment addresses the create's properties by these keys.
    const fn addressing(mut self, renamed: &'static [(&'static str, &'static str)]) -> Self {
        self.property_name_overrides = renamed;
        self
    }

    /// The same row, whose environment's driver addresses the type's options by these keys.
    const fn addressing_options(
        mut self,
        renamed: &'static [(&'static str, &'static str)],
    ) -> Self {
        self.option_name_overrides = renamed;
        self
    }

    /// The same row, whose environment takes none of these create properties.
    const fn excluding(mut self, excluded: &'static [&'static str]) -> Self {
        self.property_exclusions = excluded;
        self
    }

    /// The same row, whose environment admits connections created with these authentication
    /// types and no other.
    const fn authenticated_by(mut self, types: &'static [&'static str]) -> Self {
        self.supported_authentication_types = types;
        self
    }

    /// The authentication types a connection reached from this environment may be created
    /// with, as the configuration reports them: the ones the catalog records for THIS
    /// environment, and otherwise the ones the type itself is published with (`published`).
    #[must_use]
    pub fn reported_authentication_types(&self, published: &[String]) -> Vec<String> {
        if self.supported_authentication_types.is_empty() {
            return published.to_vec();
        }
        self.supported_authentication_types
            .iter()
            .map(|kind| (*kind).to_string())
            .collect()
    }

    /// The options this environment's driver takes, over the ones the type publishes for every
    /// environment and in the order the catalog lists them — the same rule a connector's own
    /// options follow over its family's ([`ConnectorProfile::listed_connection_options`]).
    /// `documentation_url` is where the catalog documents the connection type these options
    /// belong to.
    #[must_use]
    pub fn listed_connection_options(
        &self,
        shared_options: Vec<Property>,
        documentation_url: &str,
    ) -> Vec<Property> {
        published_over(shared_options, self.connection_options, documentation_url)
    }

    /// The connection's properties as this environment addresses them, or `None` where the
    /// catalog records none for it: the properties "specific to" that environment, reported
    /// under the keys the environment's own driver takes them under.
    #[must_use]
    pub fn published_connection_properties(
        &self,
        documentation_url: &str,
    ) -> Option<HashMap<String, Property>> {
        (!self.connection_properties.is_empty())
            .then(|| reported_properties(self.connection_properties, documentation_url))
    }

    /// The keys this environment addresses the create's properties by, keyed by the CREATE's
    /// own key as the catalog records the pair — the orientation a REPORTED configuration
    /// carries is the other way round, which `reported_name_overrides` is what turns it into.
    #[must_use]
    pub fn name_overrides(&self) -> HashMap<String, String> {
        self.property_name_overrides
            .iter()
            .map(|(property, key)| ((*property).to_string(), (*key).to_string()))
            .collect()
    }

    /// The keys this environment's driver addresses the type's OPTIONS by, keyed by the
    /// option's own key as the catalog records the pair — the same orientation the create's
    /// properties are recorded in ([`Self::name_overrides`]), so one function turns either kind
    /// into the orientation a REPORTED configuration carries
    /// (`crate::state::connection_type_catalog::reported_name_overrides`).
    #[must_use]
    pub fn option_name_overrides(&self) -> HashMap<String, String> {
        self.option_name_overrides
            .iter()
            .map(|(option, key)| ((*option).to_string(), (*key).to_string()))
            .collect()
    }

    /// The create properties this environment does not take, as the configuration reports
    /// them, or `None` where it takes every one of them — an environment the catalog records
    /// no exclusion for states none rather than an empty list.
    #[must_use]
    pub fn exclusions(&self) -> Option<Vec<String>> {
        (!self.property_exclusions.is_empty()).then(|| {
            self.property_exclusions
                .iter()
                .map(|property| (*property).to_string())
                .collect()
        })
    }
}

/// The compute environments of the analytics engine reached over JDBC whose Spark connector
/// addresses the engine by the DRIVER's own address keys and stages its bulk transfers
/// through a file system, and whose federated catalog reads it by exporting to a bucket.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const EXPORTING_WAREHOUSE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .options(&[
            PropertySpec::new("db", "The database a job reads or writes."),
            PropertySpec::new("dbSchema", "The schema of the database a job reads or writes."),
            PropertySpec::new("table", "The table a job reads or writes."),
            // RECORDED, as the shared descriptors of a relational source record it
            // ([`ConnectionFamily::listed_connection_options`]): the statement a READ runs is
            // due of that read, the table a job may name instead is not.
            PropertySpec::new("query", "The query whose result set is read.")
                .required()
                .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "staging_fs_url",
                "The file system location a transfer between the engine and the job is staged \
                 through.",
            ),
        ])
        // The engine's own driver is handed the server, the port and the database under the
        // keys it names for them, and takes no encryption switch of the create's: it carries
        // its own.
        .addressing(&[("HOST", "host"), ("PORT", "port"), ("DATABASE", "db")])
        .excluding(VENDOR_DRIVER_EXCLUSIONS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(EXPORTED_QUERY_SPILL_PROPERTIES),
];

/// What the engine running a federated query over an EXPORTING warehouse hands its connector:
/// the location the warehouse exports a queried result set to — a bucket, or a path within one,
/// which is why the form that value takes admits the prefixes under it as well — and, beside it,
/// the spill every federated query is configured with
/// ([`FEDERATED_QUERY_SPILL_PROPERTIES`], the same four descriptors).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the export
/// location is the warehouse's to write and the query reads it, so a create that names none is
/// served by the connector's own default rather than refused, which is what makes the property
/// optional. The catalog records the POSITION it presents each of these at, which is what a
/// client renders this environment's own form in ([`PropertySpec::at_position`]). The engine a
/// warehouse runs and the scale it reads a decimal at are published here too, because they are
/// the parameters of the connector that queries a RELATIONAL ENGINE and an exporting warehouse
/// is one ([`FEDERATED_DATABASE_QUERY_PROPERTIES`] publishes them for the engines read without
/// an export).
pub const EXPORTED_QUERY_SPILL_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
    EXPORT_BUCKET.at_position(5),
    DATABASE_VERSION.at_position(6),
    DEFAULT_SCALE.at_position(7),
];

/// The location an EXPORTING warehouse writes a queried result set to; see
/// [`EXPORTED_QUERY_SPILL_PROPERTIES`].
const EXPORT_BUCKET: PropertySpec = PropertySpec::new("export_bucket", "Export bucket.")
    .labelled("Export Bucket")
    .documented()
    .matching(S3_EXPORT_LOCATION_PATTERN, S3_EXPORT_LOCATION_VALIDATION);

/// The compute environments of the analytics engine whose Spark connector WRITES through a
/// staged bulk load: the script states what the load runs before and after it, whether the
/// target is emptied first, where the load is staged and how the staged data is split.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const STAGED_LOAD_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_SPARK).options(&[
        PropertySpec::new(
            "create_table_script",
            "The statement the target table is created by, where the load creates it.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "pre_actions",
            "The statements run against the engine before the load.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "post_actions",
            "The statements run against the engine after the load.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "truncate",
            "Whether the target table is emptied before the load rather than appended to.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("false")
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "staging_fs_url",
            "The file system location the load is staged through.",
        ),
        PropertySpec::new(
            "clean_staging_s3_dir",
            "Whether the staged data is deleted once the transfer has finished.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("true"),
        PropertySpec::new(
            "partition_size_in_mb",
            "The size in megabytes the staged data is split into.",
        ),
    ])];

/// The compute environments of a source a FEDERATED CATALOG queries through a connector of
/// this service's own: the engine running the federated query hands the connector a bucket to
/// spill the rows a query cannot hold in memory to, so what that environment is configured
/// with is where the spill is written and how it is encrypted.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_QUERY_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_ATHENA).properties(FEDERATED_QUERY_SPILL_PROPERTIES)];

/// What the engine running a FEDERATED QUERY hands the connector it queries a source through:
/// the bucket the rows a query cannot hold in memory are spilled to, where within it they are
/// written, and how they are encrypted. One set for every source queried that way, because
/// what is configured there is the federated engine's own spill and not the source's.
///
/// The POSITION each of them is presented at is the one its own descriptor records
/// ([`SPILL_KMS_KEY_ID_ORDER`] states those positions), so the spill is presented the same way
/// wherever it is published — beside the export location of a warehouse that exports a result
/// set ([`EXPORTED_QUERY_SPILL_PROPERTIES`]), and beside the parameters a connector of its own
/// takes ([`HBASE_CONNECTOR_PROPERTIES`]).
const FEDERATED_QUERY_SPILL_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
];

/// That same spill configuration as a reported property map, keyed as the federated query's
/// own connector takes it: what a type published as queryable through a federated catalog is
/// configured with in that environment wherever its own catalog records nothing else
/// ([`FEDERATED_QUERY_SPILL_PROPERTIES`]).
#[must_use]
pub fn federated_query_spill_properties(documentation_url: &str) -> HashMap<String, Property> {
    reported_properties(FEDERATED_QUERY_SPILL_PROPERTIES, documentation_url)
}

/// What the engine running a federated query over a RELATIONAL ENGINE hands its connector: the
/// spill every federated query is configured with ([`FEDERATED_QUERY_SPILL_PROPERTIES`], the
/// same four descriptors at the same four positions) and, after it, the parameters the
/// connector reading a DATABASE takes — the version of the engine it is reading, the scale a
/// decimal value with none of its own is read at, and whether the connector reaches the
/// services it calls on their FIPS endpoints.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): these are
/// parameters of the connector that queries a relational engine, so they are published for the
/// engines that connector reads rather than for one product.
const FEDERATED_DATABASE_QUERY_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
    DATABASE_VERSION.at_position(5),
    DEFAULT_SCALE.at_position(6),
    PropertySpec::new(
        "is_fips_enabled",
        "Whether the connector calls the FIPS 140-3 validated endpoints of the services it \
         reaches",
    )
    .documented()
    .at_position(7)
    .admitting(FIPS_CHOICES)
    .defaulting_to("false"),
];

/// The version of the engine the connector is reading, as the catalog publishes the descriptor;
/// see [`FEDERATED_DATABASE_QUERY_PROPERTIES`]. RECORDED catalog text, and recorded as a value a
/// later update may rewrite — the engine a connection reads is upgraded without the connection
/// being created again.
const DATABASE_VERSION: PropertySpec = PropertySpec::new(
    "database_version",
    "The database version being used for this connection",
)
.documented()
.updatable_after_creation();

/// The scale a decimal value with none of its own is read at; see
/// [`FEDERATED_DATABASE_QUERY_PROPERTIES`]. RECORDED catalog text: what a scale IS, stated the
/// way the catalog states it.
const DEFAULT_SCALE: PropertySpec = PropertySpec::new(
    "default_scale",
    "Default value for scale of type Numeric, representing the decimal digits in the fractional \
     part, to the right of the decimal point.",
)
.documented();

/// The two values the FIPS switch admits, in the order the catalog publishes them: the switch
/// is published with the literal it is left at first and the one that turns it on after it,
/// which is the other order the two literals are published in ([`BOOLEAN_CHOICES`] states the
/// one every other boolean of this document is published in).
const FIPS_CHOICES: &[PublishedValue] = &[
    described_value("false", "False").named("False"),
    described_value("true", "True").named("True"),
];

/// The descriptors `specs` record, as an environment's own property map reports them: keyed by
/// the key that environment's driver takes the value under, each stated when the connection is
/// created. ONE copy, so what a connector's own row publishes and what a federated query's
/// spill publishes cannot be reported differently.
fn reported_properties(
    specs: &[PropertySpec],
    documentation_url: &str,
) -> HashMap<String, Property> {
    specs
        .iter()
        .map(|spec| {
            (
                spec.name.to_string(),
                created_with(spec.property(documentation_url)),
            )
        })
        .collect()
}

/// The bucket a federated query spills to; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
///
/// Published under the label, the prose and the documentation page the catalog records for the
/// value, as every descriptor of a federated query's spill is: these are the connector
/// framework's own parameters, so one account of each of them serves every source queried that
/// way.
///
/// RECORDED: the catalog publishes NO form for this value — the bucket a query spills to is
/// matched against no pattern, unlike the location a warehouse exports a result set to
/// ([`EXPORT_BUCKET`]), so the descriptor carries no validation a client would check the value
/// against.
const SPILL_BUCKET: PropertySpec = PropertySpec::new("spill_bucket", "Spill bucket.")
    .required()
    .labelled("Spill Bucket")
    .documented()
    .at_position(SPILL_BUCKET_ORDER);

/// Where within it they are written; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
const SPILL_PREFIX: PropertySpec = PropertySpec::new("spill_prefix", "Spill prefix.")
    .labelled("Spill Prefix")
    .documented()
    .at_position(SPILL_PREFIX_ORDER);

/// The key they are encrypted with; see [`FEDERATED_QUERY_SPILL_PROPERTIES`]. The value is a
/// KMS key, which is a FORM, so the descriptor publishes the pattern a client matches it
/// against, with what that pattern requires of the value
/// ([`KMS_KEY_VALIDATION`]). The label is the one the catalog publishes the key under, which
/// names the KEY rather than the words of the property's own name.
const SPILL_KMS_KEY_ID: PropertySpec = PropertySpec::new("spill_kms_key_id", "KMS Key ID.")
    .labelled("KMS Key ID")
    .documented()
    .at_position(SPILL_KMS_KEY_ID_ORDER)
    .matching(KMS_KEY_PATTERN, KMS_KEY_VALIDATION);

/// Whether they are written unencrypted; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
///
/// The label is the one the connector framework PUBLISHES for the switch, reproduced as it is
/// published — a label the catalog records is published as recorded, not as the words of the
/// key would be spelled ([`crate::state::display_label`] composes that other label), so a
/// client renders what the service serves.
const SPILL_ENCRYPTION_SWITCH: PropertySpec =
    PropertySpec::new("disable_spill_encryption", "Disable spill encryption.")
        .labelled("Disable Spill Encrpyiton")
        .documented()
        .at_position(SPILL_ENCRYPTION_SWITCH_ORDER)
        .admitting(SPILL_ENCRYPTION_CHOICES)
        .defaulting_to("false");

/// The positions the connector framework presents its own spill parameters at, which is the
/// order a client renders that environment's form in: the key the spill is encrypted with, the
/// switch that turns the encryption off, the bucket the rows are written to and the prefix
/// within it. One set of positions for every source queried through a connector of this
/// service's own, because these are the framework's own parameters and not one source's.
const SPILL_KMS_KEY_ID_ORDER: i32 = 1;
/// See [`SPILL_KMS_KEY_ID_ORDER`].
const SPILL_ENCRYPTION_SWITCH_ORDER: i32 = 2;
/// See [`SPILL_KMS_KEY_ID_ORDER`].
const SPILL_BUCKET_ORDER: i32 = 3;
/// See [`SPILL_KMS_KEY_ID_ORDER`].
const SPILL_PREFIX_ORDER: i32 = 4;

/// The two values the spill-encryption switch admits, each under the label a console renders
/// it as and with what SETTING that value is: the catalog states what turning the switch on
/// and leaving it off each do to the rows the query spills, which is what a client renders
/// beside the choice.
const SPILL_ENCRYPTION_CHOICES: &[PublishedValue] = &[
    described_value("true", "If set to 'true', spill encryption is disabled").named("True"),
    described_value(
        "false",
        "If set to 'false' data spilled to S3 is encrypted with AES GCM",
    )
    .named("False"),
];

/// The form a KMS key is written in: the key's own identifier, or the ARN of a key of this
/// account in any partition that form names, which are the ways a key is named to the engine
/// that encrypts the spill with it.
const KMS_KEY_PATTERN: &str =
    r"^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\d{12}:key\/[a-zA-Z0-9-]+$";

/// What that form requires of the value: a key of that service, named as such.
const KMS_KEY_VALIDATION: &str = "Entry must be a valid KMS key ID";

/// What a validation the catalog publishes as a PATTERN alone requires of the value: that it
/// match the pattern, which is all such a check states about it.
pub(super) const REGULAR_EXPRESSION_VALIDATION: &str = "Entry must match the regular expression.";

/// The compute environments of the WIDE-COLUMN STORE a federated query reaches through a
/// connector of this service's own: the connector is handed the bucket a query spills through,
/// as every source queried that way is ([`FEDERATED_QUERY_SPILL_PROPERTIES`]), and beside it
/// the Kerberos configuration the cluster authenticates its callers with — whether the cluster
/// requires Kerberos at all, the principal a call is made as, the configuration files the
/// client reads it from, and the protection the cluster's own RPCs are made under. The same
/// connector is what the Python shell runtime loads, so it is configured there with the same
/// keys: they are the CONNECTOR's own parameters and not one engine's.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const HBASE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(HBASE_CONNECTOR_PROPERTIES),
    environment(COMPUTE_ENVIRONMENT_PYTHON).properties(HBASE_CONNECTOR_PROPERTIES),
];

/// What the connector reaching a wide-column store is configured with; see
/// [`HBASE_ENVIRONMENTS`].
///
/// The spill every federated query is configured with ([`FEDERATED_QUERY_SPILL_PROPERTIES`],
/// the same four descriptors at the same four positions), and after it the cluster's Kerberos
/// configuration at the positions the catalog records for it — each under the label and with
/// the account of the value this connector's own catalog publishes, which is neither composed
/// from the key nor written about it.
const HBASE_CONNECTOR_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
    PropertySpec::new(
        "kerberos_auth_enabled",
        "Kerberos authentication enabled or not",
    )
    .labelled("Kerberos authentication")
    .admitting(BOOLEAN_CHOICES)
    .defaulting_to("false")
    .at_position(5),
    PropertySpec::new(
        "kerberos_config_files_s3_reference",
        "S3 reference to Kerberos config files",
    )
    .labelled("Kerberos config files")
    .at_position(6),
    PropertySpec::new("principal_name", "Kerberos principal name")
        .labelled("Kerberos principal name")
        .at_position(7),
    PropertySpec::new(
        "hbase_rpc_protection",
        "HBase RPC protection value for Kerberos authentication",
    )
    .labelled("HBase RPC protection")
    .at_position(8),
];

/// The compute environments of the vendor's own WAREHOUSE this service maintains the connector
/// of: the engine running a federated query, the Python shell runtime and the Spark runtime all
/// load that one connector, so each is configured with the connector's own parameters — the
/// bucket a query spills through, as every source queried that way is
/// ([`FEDERATED_QUERY_SPILL_PROPERTIES`]), and the endpoint of the vendor's own API the
/// connector calls — and each takes the options its driver reads a table, a view or a query
/// through ([`BIGQUERY_CONNECTOR_OPTIONS`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const BIGQUERY_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_ATHENA)
        .properties(BIGQUERY_CONNECTOR_PROPERTIES)
        .options(BIGQUERY_CONNECTOR_OPTIONS),
    environment(COMPUTE_ENVIRONMENT_PYTHON).properties(BIGQUERY_CONNECTOR_PROPERTIES),
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .properties(BIGQUERY_CONNECTOR_PROPERTIES)
        .options(BIGQUERY_CONNECTOR_OPTIONS),
];

/// What the connector reaching that warehouse is configured with; see [`BIGQUERY_ENVIRONMENTS`].
///
/// The spill every federated query is configured with ([`FEDERATED_QUERY_SPILL_PROPERTIES`]),
/// and after it the endpoint of the vendor's own API, at the position the catalog records for
/// it — published under the label the catalog gives that endpoint and with the catalog's own
/// account of what the value is and when it is supplied, as every descriptor a connector's row
/// records is.
const BIGQUERY_CONNECTOR_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
    PropertySpec::new(
        "big_query_endpoint",
        "The URL of a BigQuery private endpoint. Use this parameter when you want to access \
         BigQuery over a private endpoint.",
    )
    .labelled("BigQuery endpoint")
    .documented()
    .at_position(5),
];

/// The options that connector's driver takes: the project the calls are billed to, the dataset a
/// view is materialised in, the table or the query a job reads, the bucket a transfer is staged
/// through, whether a view may be read at all, and how a write reaches the warehouse. See
/// [`BIGQUERY_ENVIRONMENTS`].
const BIGQUERY_CONNECTOR_OPTIONS: &[PropertySpec] = &[
    PropertySpec::new(
        "parentProject",
        "The project the calls this connection makes are billed to.",
    ),
    PropertySpec::new(
        "materializationDataset",
        "The dataset a view a job reads is materialised in.",
    ),
    PropertySpec::new("query", "The query whose result set is read.")
        .scoped_to(&[DATA_OPERATION_READ]),
    PropertySpec::new("table", "The table a job reads or writes."),
    PropertySpec::new(
        "temporaryGcsBucket",
        "The bucket a transfer between the warehouse and the job is staged through.",
    ),
    PropertySpec::new(
        "viewsEnabled",
        "Whether a job may read a view as well as a table.",
    )
    .admitting(BOOLEAN_CHOICES)
    .defaulting_to("false"),
    PropertySpec::new("writeMethod", "How a write reaches the warehouse.")
        .scoped_to(&[DATA_OPERATION_WRITE]),
];

/// The keys the Glue runtimes address a FEDERATED JDBC engine's create properties by. Both
/// runtimes reach such an engine through a JDBC driver of this service's own, which is handed
/// the address it connects to and the encryption of that connection under the keys the legacy
/// JDBC connection states them under (`ConnectionPropertyKey$JDBC_CONNECTION_URL` and
/// `ConnectionPropertyKey$JDBC_ENFORCE_SSL`) — so what the connection's own properties are
/// CALLED in those runtimes is those keys, whichever runtimes a job may use the connection
/// from.
const JDBC_DRIVER_KEYS: &[(&str, &str)] = &[
    (HOST_PROPERTY, "JDBC_CONNECTION_URL"),
    (ENGINE_ENCRYPTION_PROPERTY, ENFORCE_SSL_PROPERTY),
];

/// The compute environments of a relational engine this service ships both a runtime driver
/// and a FEDERATED-CATALOG connector for: the Spark and Python runtimes reach it through that
/// driver, under the keys the driver names ([`JDBC_DRIVER_KEYS`]), and the engine running a
/// federated query hands the connector a bucket to spill through
/// ([`FEDERATED_QUERY_SPILL_PROPERTIES`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_JDBC_ENVIRONMENTS: &[EnvironmentProfile] = &[
    // The Spark runtime's driver connects by the URL alone, so the server, the port it listens
    // on and the database within it travel in that one value: the port and the database are
    // addressed under no key of this driver's, which is what the row records as excluded.
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .addressing(JDBC_DRIVER_KEYS)
        .excluding(&[PORT_PROPERTY, DATABASE_PROPERTY]),
    environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(JDBC_DRIVER_KEYS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(FEDERATED_DATABASE_QUERY_PROPERTIES),
];

/// The compute environments of a relational engine the catalog publishes as a FEDERATED-CATALOG
/// connector ALONE: the one environment such an engine is read from is the engine running the
/// federated query, and what that engine hands its connector is what it hands the connector of
/// every relational engine it queries ([`FEDERATED_DATABASE_QUERY_PROPERTIES`]) — the query's
/// own spill, the version of the engine being read and the scale a decimal with none of its own
/// is read at. No runtime driver loads such a connector, so this row publishes the keys of
/// none: the driver keys above are what the Spark and Python runtimes call an engine's
/// properties, and neither runtime reaches an engine published for the federated catalog alone.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_ENGINE_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_ATHENA).properties(FEDERATED_DATABASE_QUERY_PROPERTIES)];

/// The compute environments of the WAREHOUSE a federated query reaches AS A DATABASE USER of
/// the warehouse: the runtimes reach it the way every federated JDBC engine is reached
/// ([`FEDERATED_JDBC_ENVIRONMENTS`]), while the engine running the federated query is handed
/// the warehouse's own account — so the authentication a connection reached from THAT
/// environment is created with is the account of the warehouse and not the identity the
/// caller's own credentials speak for, whichever of the two the TYPE is published with.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_WAREHOUSE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .addressing(JDBC_DRIVER_KEYS)
        .excluding(&[PORT_PROPERTY, DATABASE_PROPERTY]),
    environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(JDBC_DRIVER_KEYS),
    environment(COMPUTE_ENVIRONMENT_ATHENA)
        .properties(FEDERATED_DATABASE_QUERY_PROPERTIES)
        .authenticated_by(&[AUTHENTICATION_TYPE_BASIC]),
];

/// The compute environments of a DOCUMENT STORE: the Python shell runtime reaches it through
/// the same driver the Spark runtime does ([`DOCUMENT_STORE_DRIVER_KEYS`], which is what that
/// family publishes for the Spark runtime), so the store's address is called the same thing in
/// both.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const DOCUMENT_STORE_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(DOCUMENT_STORE_DRIVER_KEYS)];

/// The compute environments of a document store a FEDERATED CATALOG queries as well: the same
/// driver reads it from the two runtimes ([`DOCUMENT_STORE_ENVIRONMENTS`]), and the engine
/// running the federated query hands that store's own connector the spill every federated query
/// is configured with and the matching of the names it addresses the store's databases and
/// collections by.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_DOCUMENT_STORE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(DOCUMENT_STORE_DRIVER_KEYS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(DOCUMENT_STORE_FEDERATED_QUERY_PROPERTIES),
];

/// What the engine running a federated query over a DOCUMENT STORE hands its connector: the
/// spill every federated query is configured with ([`FEDERATED_QUERY_SPILL_PROPERTIES`], the
/// same four descriptors at the same four positions) and, at the position the catalog records
/// for it, whether that connector matches the names of the store's databases and collections
/// without regard to their case.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the matching is a
/// parameter of the connector that queries such a store, so it is published for the stores that
/// connector reads rather than for one product.
const DOCUMENT_STORE_FEDERATED_QUERY_PROPERTIES: &[PropertySpec] = &[
    SPILL_KMS_KEY_ID,
    SPILL_ENCRYPTION_SWITCH,
    SPILL_BUCKET,
    SPILL_PREFIX,
    PropertySpec::new(
        "enable_case_insensitive_match",
        "Enable case insensitive match.",
    )
    .admitting(BOOLEAN_CHOICES)
    .documented()
    .at_position(6),
];

/// The key the driver of a document store is handed the store's address under: the one
/// connection string it connects with, which is what both runtimes that load it call the
/// connection's address.
pub const DOCUMENT_STORE_DRIVER_KEYS: &[(&str, &str)] = &[("CONNECTION_URL", "connection.uri")];

/// The compute environments of a SEARCH ENGINE reached over its own HTTP API: the Spark
/// runtime reads and writes an index through the engine's own connector, which names the index
/// it works on, the query it reads by and whether a read's filters are evaluated by the engine
/// rather than by the job; the federated catalog queries that same engine through a connector
/// whose waits on the cluster and on a search are bounded, and which spills through a bucket.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const SEARCH_ENGINE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK).options(&[
        PropertySpec::new(
            "opensearch.resource",
            "The index of the engine a job reads or writes.",
        )
        .required(),
        PropertySpec::new(
            "opensearch.query",
            "The query whose matching documents are read.",
        )
        .scoped_to(&[DATA_OPERATION_READ]),
        PropertySpec::new(
            "pushdown",
            "Whether the filters of a read are evaluated by the engine rather than by the job.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("true")
        .scoped_to(&[DATA_OPERATION_READ]),
    ]),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(&[
        PropertySpec::new(
            "query_timeout_cluster",
            "The seconds a call to the cluster's own API waits before it is given up on.",
        )
        .required()
        .matching(WHOLE_SECONDS_PATTERN, WHOLE_SECONDS_VALIDATION),
        PropertySpec::new(
            "query_timeout_search",
            "The seconds a search of an index waits before it is given up on.",
        )
        .required()
        .matching(WHOLE_SECONDS_PATTERN, WHOLE_SECONDS_VALIDATION),
        // The spill this connector's row records: the bucket, the prefix within it and the
        // switch that turns the encryption off, each at the position the connector framework
        // presents it at ([`SPILL_KMS_KEY_ID_ORDER`] states those positions). This row records
        // no key for the spill, so the positions it publishes begin at the switch's.
        SPILL_BUCKET,
        SPILL_PREFIX,
        SPILL_ENCRYPTION_SWITCH,
    ]),
];

/// The form a wait published in whole seconds is written in: a count of seconds, which is a
/// whole number of at least one.
const WHOLE_SECONDS_PATTERN: &str = r"^[1-9]\d*$";

/// What that form requires of the value.
const WHOLE_SECONDS_VALIDATION: &str = "Entry must be a whole number of seconds";

/// The create property both JDBC-reached families publish for the encryption of the
/// connection ([`ENFORCE_SSL_PROPERTY`]), which a vendor's own driver addresses under no key
/// of its own.
const VENDOR_DRIVER_EXCLUSIONS: &[&str] = &[ENFORCE_SSL_PROPERTY];

/// The compute environments of the WAREHOUSE whose Spark connector addresses the warehouse by
/// the connector's own `sf`-prefixed keys: the connector is handed the account's own address,
/// the database, the schema and the warehouse a statement runs on under those keys, it takes
/// the database and the schema a job reads as options of its own beside them, and it names the
/// time zone of a transfer by a key of its own too. The engine running a FEDERATED QUERY reads
/// the warehouse by exporting a queried result set, which is what that environment is
/// configured with ([`EXPORTED_QUERY_SPILL_PROPERTIES`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const EXPORTING_WAREHOUSE_SF_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .options(SF_CONNECTOR_OPTIONS)
        .addressing(SF_DRIVER_KEYS)
        .addressing_options(SF_DRIVER_OPTION_KEYS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(EXPORTED_QUERY_SPILL_PROPERTIES),
];

/// The options that connector's own driver takes, over the ones every engine reached that way
/// publishes and after them, which is the order they are presented in
/// ([`ConnectionFamily::compute_environment_configurations`] states the positions from that
/// order): the database and the schema a statement runs in — each due of every job, read from
/// the create property that names it, which is what its reference and its template publish — and
/// whether the parts of a job's query the warehouse can evaluate are pushed down to it. The
/// table a job reads or writes and the query it reads a result set through are the ones every
/// engine reached by a driver publishes, so this row restates neither.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the label each is
/// published under, the create property it is read from and the operations it applies to are the
/// connector's own and follow from neither the key nor the family.
const SF_CONNECTOR_OPTIONS: &[PropertySpec] = &[
    PropertySpec::new(
        "sfDatabase",
        "Enter the database of the warehouse a job reads or writes.",
    )
    .required()
    .labelled("Database")
    .referencing(DATABASE_PROPERTY)
    .formatted_as("{DATABASE}")
    .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
    PropertySpec::new(
        "sfSchema",
        "Enter the schema of that database a job reads or writes.",
    )
    .required()
    .labelled("Schema")
    .referencing(SCHEMA_PROPERTY)
    .formatted_as("{SCHEMA}")
    .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
    // The connector evaluates as much of a job's query as it can IN the warehouse unless a job
    // turns that off, and it names the two states the way its own driver writes them rather
    // than as the boolean literals.
    PropertySpec::new(
        "autopushdown",
        "Select whether the parts of a job's query the warehouse can evaluate are pushed down \
         to it.",
    )
    .required()
    .labelled("Auto Pushdown")
    .admitting(&[value("on"), value("off")])
    .defaulting_to("on")
    .scoped_to(&[DATA_OPERATION_READ]),
];

/// The keys that connector's driver is handed the connection's own properties under; see
/// [`EXPORTING_WAREHOUSE_SF_ENVIRONMENTS`].
const SF_DRIVER_KEYS: &[(&str, &str)] = &[
    (HOST_PROPERTY, "sfUrl"),
    (DATABASE_PROPERTY, "sfDatabase"),
    (SCHEMA_PROPERTY, "sfSchema"),
    (WAREHOUSE_PROPERTY, "sfWarehouse"),
];

/// The key it addresses the type's own option under; see
/// [`EXPORTING_WAREHOUSE_SF_ENVIRONMENTS`].
const SF_DRIVER_OPTION_KEYS: &[(&str, &str)] = &[("TIMEZONE", "sfTimezone")];

/// The form the catalog publishes for an EXPORT LOCATION: a bucket NAME, written as an Amazon
/// S3 bucket name is, optionally followed by the path within it the result set is exported
/// under. See [`EXPORTED_QUERY_SPILL_PROPERTIES`].
const S3_EXPORT_LOCATION_PATTERN: &str =
    r"^[a-z0-9][a-z0-9.\-]{1,61}[a-z0-9](\/[a-zA-Z0-9._\-]+)*$";

/// What that form requires of the value; see [`REGULAR_EXPRESSION_VALIDATION`].
const S3_EXPORT_LOCATION_VALIDATION: &str = REGULAR_EXPRESSION_VALIDATION;

