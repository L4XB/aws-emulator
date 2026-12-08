// SPDX-License-Identifier: CC0-1.0

//! The shapes this service answers with that carry a member the model SNAPSHOT does not
//! declare.
//!
//! The snapshot in `smithy-model/` is kept exactly as shipped, and the derive admits only
//! members the model it is given declares — so each of these shapes is declared here instead,
//! from the small overlay model beside the snapshot (`local-additions.json`), which restates
//! the snapshot's own member list and adds the ones AWS answers with. Nothing about the wire
//! is hand-written: the member names, the shape ids and the traits all come from that file.
//!
//! | Shape | What the overlay adds |
//! |---|---|
//! | `Table` | `CatalogIdentifier`, `DatabaseId`, `IsRowFilteringEnabled` — the catalog and database identity the Data Catalog attributes every table it answers with to, and the row-filtering flag it reports beside the table's row-level security policy |
//! | `Database` | `CatalogIdentifier`, `DatabaseId` — the same attribution on a database |
//! | `Catalog` | `CatalogIdentifier`, `CatalogType` — the catalog a read is served from, under both the id a client keys on and the KIND of catalog it is |
//! | `Blueprint` | `Version` — the version of the definition a registration holds |
//! | `JobRun` | `ExecutionArguments` — the arguments the run's START supplied, which every read of a run answers with beside the job's own |
//! | `Session` | `Timeout` — the span a session was created with |
//! | `PrincipalPermissions`, `ErrorDetail` | `__type` — the awsJson type discriminator the Data Catalog writes onto these nested structures |
//! | `PutDataCatalogExportConfigurationInput` | `ExportSetting`, `EncryptionConfiguration` — the catalog-wide export setting and the export's encryption, which this write states at the top of the request |
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it from the model and lists only the modules the generator rendered — which drops
//! a hand-authored module's `mod` line and stops the crate building. The declaration
//! therefore lives in the module the generator does not write, and the file stays here beside
//! the shapes it is rendered with. The generated `shared_types.rs` re-exports every type
//! below, so `use super::types::*` in a handler resolves it exactly as it resolves a rendered
//! shape.
#![allow(unused_imports)]

// The shapes these ones' members target are the MODELLED ones, rendered from the snapshot
// beside the other generated types: only the shapes below are declared here, so their members
// read and write exactly the types every other shape of this crate does. Reached by their
// absolute path rather than through `super`, because this module is declared from
// `crate::service::types_local` (the module a model update does not rewrite) rather than from
// the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// A Data Catalog TABLE, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#Table",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub name: String,
    pub database_name: Option<String>,
    pub description: Option<String>,
    pub owner: Option<String>,
    pub create_time: Option<::aws_smithy_types::DateTime>,
    pub update_time: Option<::aws_smithy_types::DateTime>,
    pub last_access_time: Option<::aws_smithy_types::DateTime>,
    pub last_analyzed_time: Option<::aws_smithy_types::DateTime>,
    pub retention: i32,
    pub storage_descriptor: Option<StorageDescriptor>,
    pub partition_keys: Option<Vec<Column>>,
    pub view_original_text: Option<String>,
    pub view_expanded_text: Option<String>,
    pub table_type: Option<String>,
    pub parameters: Option<std::collections::HashMap<String, String>>,
    pub created_by: Option<String>,
    pub is_registered_with_lake_formation: bool,
    pub target_table: Option<TableIdentifier>,
    pub catalog_id: Option<String>,
    pub version_id: Option<String>,
    pub federated_table: Option<FederatedTable>,
    pub view_definition: Option<ViewDefinition>,
    pub is_multi_dialect_view: Option<bool>,
    pub is_materialized_view: Option<bool>,
    pub iceberg_table_metadata: Option<IcebergTableMetadata>,
    pub status: Option<Box<TableStatus>>,
    pub catalog_identifier: Option<String>,
    pub database_id: Option<String>,
    pub is_row_filtering_enabled: Option<bool>,
    pub rls_properties: Option<RLSProperties>,
}

/// A Data Catalog DATABASE, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#Database",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct Database {
    pub name: String,
    pub description: Option<String>,
    pub location_uri: Option<String>,
    pub parameters: Option<std::collections::HashMap<String, String>>,
    pub create_time: Option<::aws_smithy_types::DateTime>,
    pub create_table_default_permissions: Option<Vec<PrincipalPermissions>>,
    pub target_database: Option<DatabaseIdentifier>,
    pub catalog_id: Option<String>,
    pub federated_database: Option<FederatedDatabase>,
    pub catalog_identifier: Option<String>,
    pub database_id: Option<String>,
}

/// A CATALOG, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#Catalog",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub catalog_id: Option<String>,
    pub name: String,
    pub resource_arn: Option<String>,
    pub description: Option<String>,
    pub parameters: Option<std::collections::HashMap<String, String>>,
    pub create_time: Option<::aws_smithy_types::DateTime>,
    pub update_time: Option<::aws_smithy_types::DateTime>,
    pub target_redshift_catalog: Option<TargetRedshiftCatalog>,
    pub federated_catalog: Option<FederatedCatalog>,
    pub catalog_properties: Option<CatalogPropertiesOutput>,
    pub create_table_default_permissions: Option<Vec<PrincipalPermissions>>,
    pub create_database_default_permissions: Option<Vec<PrincipalPermissions>>,
    pub allow_full_table_external_data_access: Option<String>,
    pub catalog_identifier: Option<String>,
    pub catalog_type: Option<String>,
}

/// A BLUEPRINT registration, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#Blueprint",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct Blueprint {
    pub name: Option<String>,
    pub description: Option<String>,
    pub created_on: Option<::aws_smithy_types::DateTime>,
    pub last_modified_on: Option<::aws_smithy_types::DateTime>,
    pub parameter_spec: Option<String>,
    pub blueprint_location: Option<String>,
    pub blueprint_service_location: Option<String>,
    pub status: Option<String>,
    pub error_message: Option<String>,
    pub version: Option<i32>,
    pub last_active_definition: Option<LastActiveDefinition>,
}

/// A JOB RUN, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#JobRun",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct JobRun {
    pub id: Option<String>,
    pub attempt: i32,
    pub previous_run_id: Option<String>,
    pub trigger_name: Option<String>,
    pub job_name: Option<String>,
    pub job_mode: Option<String>,
    pub job_run_queuing_enabled: Option<bool>,
    pub started_on: Option<::aws_smithy_types::DateTime>,
    pub last_modified_on: Option<::aws_smithy_types::DateTime>,
    pub completed_on: Option<::aws_smithy_types::DateTime>,
    pub job_run_state: Option<String>,
    pub arguments: Option<std::collections::HashMap<String, String>>,
    pub error_message: Option<String>,
    pub predecessor_runs: Option<Vec<Predecessor>>,
    pub allocated_capacity: i32,
    pub execution_time: i32,
    pub timeout: Option<i32>,
    pub max_capacity: Option<f64>,
    pub worker_type: Option<String>,
    pub number_of_workers: Option<i32>,
    pub security_configuration: Option<String>,
    pub log_group_name: Option<String>,
    pub notification_property: Option<NotificationProperty>,
    pub glue_version: Option<String>,
    pub dpu_seconds: Option<f64>,
    pub execution_class: Option<String>,
    pub maintenance_window: Option<String>,
    pub profile_name: Option<String>,
    pub state_detail: Option<String>,
    pub execution_role_session_policy: Option<String>,
    pub execution_arguments: Option<std::collections::HashMap<String, String>>,
}

/// An interactive SESSION, as every read of one answers with it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#Session",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub id: Option<String>,
    pub created_on: Option<::aws_smithy_types::DateTime>,
    pub status: Option<String>,
    pub error_message: Option<String>,
    pub description: Option<String>,
    pub role: Option<String>,
    pub command: Option<SessionCommand>,
    pub default_arguments: Option<std::collections::HashMap<String, String>>,
    pub connections: Option<ConnectionsList>,
    pub progress: f64,
    pub max_capacity: Option<f64>,
    pub security_configuration: Option<String>,
    pub glue_version: Option<String>,
    pub number_of_workers: Option<i32>,
    pub worker_type: Option<String>,
    pub completed_on: Option<::aws_smithy_types::DateTime>,
    pub execution_time: Option<f64>,
    pub dpu_seconds: Option<f64>,
    pub idle_timeout: Option<i32>,
    pub timeout: Option<i32>,
    pub profile_name: Option<String>,
    pub session_type: Option<String>,
}

/// The permissions granted to a principal, as the Data Catalog nests them in a database and a
/// catalog it answers with.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#PrincipalPermissions",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct PrincipalPermissions {
    pub principal: Option<DataLakePrincipal>,
    pub permissions: Option<Vec<String>>,
    pub __type: Option<String>,
}

/// The details of one error, as the Data Catalog nests them in a batch answer.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#ErrorDetail",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct ErrorDetail {
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub __type: Option<String>,
}

/// The INPUT of `PutDataCatalogExportConfiguration`, which carries two members beyond the
/// snapshot's: the catalog-wide `ExportSetting`, and the `EncryptionConfiguration` the export's
/// data is protected with.
///
/// The recorded refusals of this write name that setting member — a put that states no setting
/// is refused for `ExportSetting`, and a put whose setting is outside the value set
/// `ExportSetting` declares is refused with the constraint clause at the member path
/// `exportSetting` — so the member is on the wire of this operation and a client may state the
/// catalog's export setting ONCE instead of per export. The snapshot binds only the three
/// per-export structures, each of which carries its own setting.
///
/// The ENCRYPTION member is on this wire for the same reason: a recorded write states the
/// export's encryption at the top of the request, and the refusal of a second write that names
/// an encryption the export's table bucket does not use is decided against it
/// ([`crate::state::requested_export_encryption`], which reads it beside the
/// `EncryptionConfiguration` the snapshot nests inside `S3TablesConfiguration`). A member
/// nothing declares is dropped by awsJson1_1 before any handler runs, which is a re-encryption
/// stored as a no-op success.
///
/// It is declared here rather than in the generated `types/` module for the reason the shapes
/// above are, with one more: this one is also DESERIALIZED, which is the route the hand-written
/// schema module (`types/recorded_catalog_members.rs`) does not serve. Everything about the
/// wire — the member names, their targets, and the value set the boundary holds the setting to
/// — comes from the overlay model, so a value outside that set earns the constraint refusal
/// every other modelled enum member earns.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#PutDataCatalogExportConfigurationInput",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct PutDataCatalogExportConfigurationInput {
    pub client_token: Option<String>,
    pub s3_tables_configuration: Option<S3TablesConfiguration>,
    pub assets: Option<AssetsExport>,
    pub lineage: Option<LineageExport>,
    pub data_quality: Option<DataQualityExport>,
    pub export_setting: Option<String>,
    pub encryption_configuration: Option<ExportEncryptionConfiguration>,
}
