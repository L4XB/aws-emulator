// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-mgn-applicationmigrationservice service.
//!
//! mgn is account-scoped: an operation acting on an account this service is not
//! initialized in refuses with `UninitializedAccountException` (HTTP 400). The ONE account
//! this emulator presents credentials for is an account the service is initialized in from
//! the moment the store comes up, and every OTHER account — the linked-account path an
//! `accountID` member addresses — is initialized only by an `InitializeService` CONCLUDED
//! for it, so what the gate answers is derived from the initializations this store holds and
//! from nothing else (see [`InitializedAccounts`]). That record and the
//! application records live in ONE store here, so every handler reads and writes the same
//! state.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The network-migration JOB concern: the jobs a pipeline stage records against an
/// execution, and the refusals the operations that start them word. Re-exported, so a
/// handler reaches every part of this service's state through `crate::state`.
mod network_migration_jobs;
pub use network_migration_jobs::*;

/// The network-migration JOB PROGRESS concern: the steps each stage of the pipeline runs,
/// and where one run of a stage has got to. Re-exported like every other part of this
/// state.
mod network_migration_job_progress;
pub use network_migration_job_progress::*;

/// The MIGRATION JOB concern: the jobs `StartTest`, `StartCutover` and
/// `TerminateTargetInstances` record against an account's source servers, which
/// `DescribeJobs` reports. Re-exported like every other part of this state.
mod migration_jobs;
pub use migration_jobs::*;

/// The network-migration CODE-GENERATION job concern: the run
/// `StartNetworkMigrationCodeGeneration` records against an execution. Re-exported like
/// every other part of this state.
mod network_migration_code_generation_jobs;
pub use network_migration_code_generation_jobs::*;

/// The network-migration MAPPING UPDATE job concern: the job
/// `StartNetworkMigrationMappingUpdate` records against an execution to apply the caller's
/// modifications to the generated mappings, which `ListNetworkMigrationMappingUpdates`
/// reports. Re-exported like every other part of this state.
mod network_migration_mapping_update_jobs;
pub use network_migration_mapping_update_jobs::*;

/// The network-migration DEPLOYER job concern: the deployment job
/// `StartNetworkMigrationDeployment` records against an execution to build the target
/// network from the templates its code-generation run produced, which
/// `ListNetworkMigrationDeployments` reports. Re-exported like every other part of this
/// state.
mod network_migration_deployer_jobs;
pub use network_migration_deployer_jobs::*;

/// The network-migration DEPLOYED STACK concern: the CloudFormation stacks a deployment run
/// asks CloudFormation to stand up for an execution's segments, which
/// `ListNetworkMigrationDeployedStacks` reports. Re-exported like every other part of this
/// state.
mod network_migration_deployed_stacks;
pub use network_migration_deployed_stacks::*;

/// The network-migration CODE-GENERATION SEGMENT concern: the components a code-generation
/// run turns into code, which `ListNetworkMigrationCodeGenerationSegments` reports.
/// Re-exported like every other part of this state.
mod network_migration_code_generation_segments;
pub use network_migration_code_generation_segments::*;

/// The network-migration MAPPER SEGMENT concern: the groupings of network resources a
/// mapping run translates a definition's sources into, which
/// `ListNetworkMigrationMapperSegments` reports. Re-exported like every other part of this
/// state.
mod network_migration_mapper_segments;
pub use network_migration_mapper_segments::*;

/// The network-migration SOURCE EXPORT concern: the object a caller staged for one of a
/// definition's source configurations, and the network construct a mapping run translates
/// out of it. Re-exported like every other part of this state.
mod network_migration_source_export;
pub use network_migration_source_export::*;

/// The TARGET NETWORK CIDR concern: the subnets the service provisions for a network
/// migration definition's target network, and the space it provisions them from.
/// Re-exported like every other part of this state.
mod target_network_cidrs;
pub use target_network_cidrs::*;

/// The IMPORT FILE ENRICHMENT concern: the job `StartImportFileEnrichment` records and
/// `ListImportFileEnrichments` reports. Re-exported like every other part of this state.
mod import_file_enrichments;
pub use import_file_enrichments::*;

/// The NETWORK IMPORT FILE an enrichment reads and the ENRICHED file it writes, as a module
/// of its own: a handler reaches it through `crate::state::import_file_enrichment_sheet`.
pub mod import_file_enrichment_sheet;

/// The SUBNETS an enrichment places a private address in, resolved against Amazon EC2 — the
/// service that owns them. Re-exported like every other part of this state.
pub mod ec2_subnets;

/// The CONNECTOR concern: the connectors `CreateConnector` mints and `ListConnectors`
/// reports. Re-exported like every other part of this state.
mod connectors;
pub use connectors::*;

/// The WAVE concern: the waves `CreateWave` mints and `ListWaves` reports. Re-exported
/// like every other part of this state.
mod waves;
pub use waves::*;

/// The SOURCE-SERVER MEMBERSHIP concern: which application each source server belongs
/// to, which `AssociateSourceServers` records and `DisassociateSourceServers` clears.
/// Re-exported like every other part of this state.
mod application_membership;
pub use application_membership::*;

/// The LAUNCH CONFIGURATION TEMPLATE concern: the templates an account holds, which
/// `DeleteLaunchConfigurationTemplate` removes. Re-exported like every other part of
/// this state.
mod launch_configuration_templates;
pub use launch_configuration_templates::*;

/// The REPLICATION CONFIGURATION TEMPLATE concern: the templates an account holds,
/// which `DescribeReplicationConfigurationTemplates` reports. Re-exported like every
/// other part of this state.
mod replication_configuration_templates;
pub use replication_configuration_templates::*;

/// The ACCOUNT INITIALIZATION concern: what `InitializeService` establishes in the
/// account's IAM before it records the account as initialized, and how an attempt that
/// could not establish it is worded. Re-exported like every other part of this state.
mod account_initialization;
pub use account_initialization::*;

/// The REMOTE SOURCE ACTION concern: the source actions `CreateRemoteSourceAction`
/// mints and `ListRemoteSourceActions` reports. Re-exported like every other part of
/// this state.
mod remote_source_actions;
pub use remote_source_actions::*;

/// The REMOTE SOURCE ACTION JOB concern: the jobs `StartRemoteSourceActionJob` records
/// and the per-source-server invocations they run. Re-exported like every other part of
/// this state.
mod remote_source_action_jobs;
pub use remote_source_action_jobs::*;

/// The LAUNCH CONFIGURATION DEFAULTS concern: the volume defaults a source server's
/// launches are configured from. Re-exported like every other part of this state.
mod launch_configuration_defaults;
pub use launch_configuration_defaults::*;

/// The SOURCE SERVER POST-MIGRATION CUSTOM ACTION concern: the actions
/// `PutSourceServerAction` writes onto a source server and `ListSourceServerActions`
/// reports. Re-exported like every other part of this state.
mod source_server_actions;
pub use source_server_actions::*;

/// The NETWORK MIGRATION INSIGHT concern: the insights the network-migration pipeline's
/// producers record against a definition, which `ListNetworkMigrationInsights` reports.
/// Re-exported like every other part of this state.
mod network_migration_insights;
pub use network_migration_insights::*;

/// The IMPORT concern: the import task `StartImport` records, what running its inventory
/// sheet placed in the account's waves, applications and source servers, and the rows it
/// could not place, which `ListImports` and `ListImportErrors` report. Re-exported like
/// every other part of this state.
mod imports;
pub use imports::*;

/// The EXPORT concern: the export task `StartExport` records, the inventory sheet it writes
/// out of the account's waves, applications and source servers, and what it ran into.
/// Re-exported like every other part of this state.
mod exports;
pub use exports::*;

/// The INVENTORY SHEET an import reads: the ONE reading of what each column of the import
/// template names. Re-exported, so a handler reaches it through `crate::state` like every
/// other part of this state.
pub mod import_sheet;
pub use import_sheet::{SheetFault, SheetRow};

/// WRITING that same sheet, which is what an export delivers. Re-exported like every other
/// part of this state.
pub mod export_sheet;

use crate::ops::types::{
    ApplicationAggregatedStatus, CidrMapping, ConflictException, ConnectorSsmCommandConfig,
    CreateApplicationOutput, CreateConnectorOutput, CreateNetworkMigrationDefinitionOutput,
    CreateReplicationConfigurationTemplateOutput, CreateWaveOutput, DataReplicationInfo,
    ErrorDetails, InsightMessage, InternalServerException, Job as JobShape, LaunchedInstance,
    LifeCycle, LifeCycleLastCutoverInitiated, LifeCycleLastTestInitiated, ParticipatingServer,
    NetworkMigrationExecution as NetworkMigrationExecutionShape,
    NetworkMigrationInsight as NetworkMigrationInsightShape, NetworkMigrationJobProgress,
    NetworkMigrationJobProgressStep, NetworkMigrationMappingJobDetails,
    NetworkMigrationMappingUpdateJobDetails, OperationUnion, SegmentOperation,
    StartNetworkMigrationMappingUpdateConstruct, StartNetworkMigrationMappingUpdateSegment,
    CodeGenerationOutputFormatStatusDetails, NetworkMigrationCodeGenerationJobDetails,
    NetworkMigrationDeployerJobDetails,
    RemoteSourceAction as RemoteSourceActionShape,
    RemoteSourceActionInvocation as RemoteSourceActionInvocationShape,
    RemoteSourceActionInvocationResult, RemoteSourceActionJob as RemoteSourceActionJobShape,
    ResourceNotFoundException, ServiceQuotaExceededException, SourceConfiguration,
    SourceProperties, SourceServerConnectorAction, SourceServerVolumeConfiguration,
    StorageConfiguration, TargetNetwork, TargetS3Configuration, UninitializedAccountException,
    UpdateSourceServerOutput, UpdateSourceServerReplicationTypeOutput, ValidationException,
    ValidationExceptionField, WaveAggregatedStatus,
};

/// The region an ARN carries when the request names none: the emulator's default.
const DEFAULT_REGION: &str = "us-east-1";

/// The `arnNamespace` / sigv4 name of this service, as the service's Smithy model
/// records it (`smithy_query(query="service_info")` -> `awsService.arnNamespace`).
///
/// Public because it is also the namespace this service's IAM actions are published under
/// (`mgn:<OperationName>`), which `crate::service::authorization` asks IAM about: the ARNs
/// this service mints and the actions a refusal names must spell one namespace.
pub const ARN_NAMESPACE: &str = "mgn";

/// The `applicationID` prefix the model's `^app-[0-9a-zA-Z]{17}$` pattern requires.
const APPLICATION_ID_PREFIX: &str = "app-";

/// How many `[0-9a-zA-Z]` characters follow the prefix of an `ApplicationID`
/// (model pattern `^app-[0-9a-zA-Z]{17}$`, length 21..21).
const APPLICATION_ID_BODY_LEN: usize = 17;

/// The `sourceServerID` prefix the model's `^s-[0-9a-zA-Z]{17}$` pattern requires.
const SOURCE_SERVER_ID_PREFIX: &str = "s-";

/// The `networkMigrationDefinitionID` prefix the model's `^nmd-[0-9a-zA-Z]{17}$`
/// pattern requires.
const NETWORK_MIGRATION_DEFINITION_ID_PREFIX: &str = "nmd-";

/// How many `[0-9a-zA-Z]` characters follow the prefix of a
/// `NetworkMigrationDefinitionID` (model pattern `^nmd-[0-9a-zA-Z]{17}$`, length
/// 21..21).
const NETWORK_MIGRATION_DEFINITION_ID_BODY_LEN: usize = 17;

/// The `VpcProvisioningStrategy` value that migrates into VPCs that already exist —
/// the only one a network migration definition may carry CIDR mappings under, as the
/// model documents `cidrMappings` ("CIDR mappings can be provided only when
/// `vpcProvisioningStrategy` is set to `USE_EXISTING`").
pub const VPC_PROVISIONING_USE_EXISTING: &str = "USE_EXISTING";

/// The `DefinitionType` a network migration definition is maintained under when the
/// request that created it named none.
///
/// The model documents the resolution on the member itself
/// (`smithy_query(query="shape",shape="CreateNetworkMigrationDefinitionRequest")` ->
/// `definitionType`: "If you omit this value, the definition type is `MIGRATION`"), so
/// it is the service's own value rather than a choice of the emulator's.
pub const DEFAULT_DEFINITION_TYPE: &str = "MIGRATION";

/// The `VpcProvisioningStrategy` a network migration definition is maintained under
/// when the request that created it named none.
///
/// Optional on the create like [`DEFAULT_DEFINITION_TYPE`], and resolved the same
/// way: of the two values the model declares
/// (`smithy_query(query="shape",shape="VpcProvisioningStrategy")`: `CREATE_NEW` |
/// `USE_EXISTING`), `CREATE_NEW` is the one that needs nothing else on the record,
/// while `USE_EXISTING` names VPCs of the target account the definition would have to
/// carry CIDR mappings for.
/// The `outboundCidr` and `inspectionCidr` of a target network the create named none for
/// are not resolved here: they are the subnets the SERVICE provisions, handed out of the
/// space it provisions from by
/// [`ComAmazonawsMgnApplicationmigrationserviceState::provision_target_network_cidrs`], so
/// that no two definitions of one account are given the same block. See
/// `state/target_network_cidrs.rs`.
pub const DEFAULT_VPC_PROVISIONING_STRATEGY: &str = "CREATE_NEW";

/// The `TargetDeployment` a network migration definition is maintained under when the
/// request that created it named none.
///
/// The member is optional on the create and carries no `@default`
/// (`smithy_query(query="shape",shape="TargetDeployment")`: `SINGLE_ACCOUNT` |
/// `MULTI_ACCOUNT`), but a definition is migrated into either one account or several, so the
/// service maintains a deployment target for every definition and a definition created
/// without one is maintained as a single-account one: RECORDED, a read of a definition whose
/// create named no deployment target reports `SINGLE_ACCOUNT`.
///
/// What the CREATE answers is not this value: that response states the definition as the
/// request stated it, so a create that named no deployment target answers none — see
/// `crate::ops::create_network_migration_definition`.
pub const DEFAULT_TARGET_DEPLOYMENT: &str = "SINGLE_ACCOUNT";

/// How many `[0-9a-zA-Z]` characters follow the prefix of a `SourceServerID`
/// (model pattern `^s-[0-9a-zA-Z]{17}$`, length 19..19).
const SOURCE_SERVER_ID_BODY_LEN: usize = 17;

/// The most applications this store holds at a time — per account AND in total.
///
/// This is the emulator's own bound on a caller-driven growth site, not a claim about
/// any AWS quota: without it a caller looping `CreateApplication` grows the process
/// heap without end. `CreateApplication` checks the account's count and the whole
/// store's count against it and refuses past either with the modelled
/// `ServiceQuotaExceededException`, so the record count cannot be multiplied by
/// varying the request's `accountID`. `DeleteApplication` releases records, so a
/// maximum count needs no eviction policy behind it.
pub const APPLICATION_QUOTA: usize = 1_000;

/// The most source servers this store holds at a time — per account AND in total.
///
/// The emulator's own bound on the source-server growth site, not a claim about any
/// AWS quota: the same reasoning as [`APPLICATION_QUOTA`]. Whatever registers a source
/// server checks [`ComAmazonawsMgnApplicationmigrationserviceState::source_server_store_is_full`]
/// before minting anything, so the record count cannot be grown past the bound by
/// varying the request's `accountID`.
pub const SOURCE_SERVER_QUOTA: usize = 1_000;

/// The most accounts this store tracks as initialized at a time.
///
/// The emulator's own bound on the other caller-driven growth site: the account
/// keyspace. `InitializeService` initializes only the caller's own account (it models
/// no `accountID` member), so the set holds one entry in practice — this bound makes
/// that structural rather than incidental, and `InitializeService` refuses past it
/// with the modelled `ValidationException`.
pub const ACCOUNT_QUOTA: usize = 16;

/// The most network migration definitions this store holds at a time — per account
/// AND in total.
///
/// The emulator's own bound on the network-migration-definition growth site, not a
/// claim about any AWS quota: the same reasoning as [`APPLICATION_QUOTA`].
/// `CreateNetworkMigrationDefinition` checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_definition_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`, so the record count cannot be grown past the bound.
pub const NETWORK_MIGRATION_DEFINITION_QUOTA: usize = 1_000;

/// The `ExecutionStatus` value an execution carries before anything has started it:
/// the status a definition's staged execution waits in (the model's `ExecutionStatus`
/// values are `PENDING`, `STARTED`, `SUCCEEDED`, `FAILED`).
pub const EXECUTION_STATUS_PENDING: &str = "PENDING";

/// The `ExecutionStatus` value an execution carries while a stage of it is running: a
/// `Start*` operation of the pipeline has started work on it and that work has not
/// finished the whole run.
pub const EXECUTION_STATUS_STARTED: &str = "STARTED";

/// The `ExecutionStatus` value an execution carries once the work of the stage it is at
/// is due to have finished: the stage's job ran to its completion instant, so the run
/// the caller started succeeded.
pub const EXECUTION_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The `ExecutionStage` value a staged execution waits at: the first stage of the
/// network migration pipeline, which a definition's execution is staged for (the
/// model's `ExecutionStage` values are `MAPPING`, `CODE_GENERATION`, `DEPLOY`,
/// `DEPLOYED_STACKS_DELETION`, `ANALYZE`).
pub const EXECUTION_STAGE_MAPPING: &str = "MAPPING";

/// The `ExecutionStageActivity` value an execution carries while its mapping run is
/// the work in flight (the model's `ExecutionStageActivity` values are `MAPPING`,
/// `MAPPING_UPDATE`, `CODE_GENERATION`, `DEPLOY`, `DEPLOYED_STACKS_DELETION`,
/// `ANALYZE`).
pub const EXECUTION_ACTIVITY_MAPPING: &str = "MAPPING";

/// The `ExecutionStageActivity` value an execution carries while a mapping UPDATE run is
/// the work in flight: the activity of applying the caller's modifications to the mappings
/// the mapping stage generated, which is an activity of that same stage
/// ([`EXECUTION_STAGE_MAPPING`]) — the model declares `MAPPING_UPDATE` among the
/// `ExecutionStageActivity` values listed on [`EXECUTION_ACTIVITY_MAPPING`] and declares no
/// such `ExecutionStage`.
pub const EXECUTION_ACTIVITY_MAPPING_UPDATE: &str = "MAPPING_UPDATE";

/// The `ExecutionStage` value an execution carries once its analysis run is the stage
/// in flight: the pipeline's analysis stage (one of the `ExecutionStage` values listed
/// on [`EXECUTION_STAGE_MAPPING`]).
pub const EXECUTION_STAGE_ANALYZE: &str = "ANALYZE";

/// The `ExecutionStageActivity` value an execution carries while its analysis run is
/// the work in flight (one of the `ExecutionStageActivity` values listed on
/// [`EXECUTION_ACTIVITY_MAPPING`]).
pub const EXECUTION_ACTIVITY_ANALYZE: &str = "ANALYZE";

/// The `ExecutionStage` value an execution carries once its code-generation run is the
/// stage in flight: the pipeline's code-generation stage (one of the `ExecutionStage`
/// values listed on [`EXECUTION_STAGE_MAPPING`]).
pub const EXECUTION_STAGE_CODE_GENERATION: &str = "CODE_GENERATION";

/// The `ExecutionStageActivity` value an execution carries while its code-generation run
/// is the work in flight (one of the `ExecutionStageActivity` values listed on
/// [`EXECUTION_ACTIVITY_MAPPING`]).
pub const EXECUTION_ACTIVITY_CODE_GENERATION: &str = "CODE_GENERATION";

/// The `ExecutionStage` value an execution carries once its deployment run is the stage in
/// flight: the pipeline's deployment stage (one of the `ExecutionStage` values listed on
/// [`EXECUTION_STAGE_MAPPING`]).
pub const EXECUTION_STAGE_DEPLOY: &str = "DEPLOY";

/// The `ExecutionStageActivity` value an execution carries while its deployment run is the
/// work in flight (one of the `ExecutionStageActivity` values listed on
/// [`EXECUTION_ACTIVITY_MAPPING`]).
pub const EXECUTION_ACTIVITY_DEPLOY: &str = "DEPLOY";

/// The most network migration executions this store holds at a time — per account AND
/// in total.
///
/// The emulator's own bound on the execution growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. Whatever records an execution
/// goes through
/// [`ComAmazonawsMgnApplicationmigrationserviceState::insert_network_migration_execution`],
/// which refuses past the bound rather than growing the heap without end.
pub const NETWORK_MIGRATION_EXECUTION_QUOTA: usize = 1_000;

/// The accounts this service is initialized for — the set the account gate every
/// account-gated operation reads consults
/// ([`ComAmazonawsMgnApplicationmigrationserviceState::is_initialized`]).
///
/// Its DEFAULT holds the ONE account this emulator presents credentials for
/// (`::engine::emulator_account_id`), and no other. Whether Application Migration Service is
/// initialized in an account is a fact about that ACCOUNT, established out of band of the
/// API the account's clients call — the recorded service answers a client's very first
/// `CreateApplication` with the created application, having been initialized in that account
/// before any call this store sees — so the account this emulator serves is presented as an
/// account the service is initialized in, and every operation whose model declares
/// `UninitializedAccountException` answers a request acting on it by the operation's own
/// contract from the first call.
///
/// Every OTHER account starts out holding nothing: a gated operation naming it answers the
/// modelled refusal until an initialization is recorded for it.
///
/// `InitializeService` is the only writer the API exposes: it establishes what an initialized
/// account holds in the account's IAM ([`establish_account_initialization`]), answers the
/// modelled failure when it could not, records the caller's account, and is
/// idempotent — the record being a set membership, recording an account already in the set
/// changes nothing — so for the served account it is the re-establishment of what the
/// account already holds. An initialization that could not be established records
/// nothing.
///
/// An account OTHER than the one the caller's credentials speak for — the linked-account
/// path an operation's `accountID` member addresses — is never put in the set by a call
/// signed for another account: initializing such an account needs that
/// account's own credentials, which this emulator has no way to present. So that account
/// answers the modelled refusal however often the caller's own account is initialized, and
/// that refusal is what a gated operation naming it reports — as does an account whose
/// record was taken back out ([`Self::remove`]), the served one included.
///
/// A set of account ids and nothing more, with the four operations this crate makes of it:
/// [`Self::contains`], [`Self::insert`], [`Self::remove`] and [`Self::len`]. It is not a
/// [`HashSet`] a caller can empty wholesale: nothing but this set's own default and a
/// recorded initialization puts an account in it, and nothing but [`Self::remove`] takes one
/// back out.
#[derive(Debug)]
pub struct InitializedAccounts(HashSet<String>);

/// The set a store comes up with: the initialization of the ONE account this emulator
/// presents credentials for, and nothing else. See this type's own docs for why that account
/// is initialized without a call and every other account is not.
impl Default for InitializedAccounts {
    fn default() -> Self {
        Self(HashSet::from([::engine::emulator_account_id().to_string()]))
    }
}

impl InitializedAccounts {
    /// Whether this set holds `account_id`.
    #[must_use]
    pub fn contains(&self, account_id: &str) -> bool {
        self.0.contains(account_id)
    }

    /// Record `account_id`, and answer whether it was not already there.
    pub fn insert(&mut self, account_id: impl Into<String>) -> bool {
        self.0.insert(account_id.into())
    }

    /// Take `account_id` back out, and answer whether it was there.
    ///
    /// Nothing in this service's API removes an account's initialization — AWS publishes no
    /// such operation — so this serves a caller that has to put an account this store holds
    /// an initialization of back in the position every account starts in.
    pub fn remove(&mut self, account_id: &str) -> bool {
        self.0.remove(account_id)
    }

    /// How many accounts this set holds, which is what [`ACCOUNT_QUOTA`] bounds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this set holds no account at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Per-service state for com-amazonaws-mgn-applicationmigrationservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsMgnApplicationmigrationserviceState {
    /// The accounts this service is initialized for: the account this emulator serves, which
    /// comes up initialized, and every account a concluded `InitializeService` recorded an
    /// initialization for — see [`InitializedAccounts`]. Bounded by [`ACCOUNT_QUOTA`].
    pub initialized_accounts: InitializedAccounts,
    /// Every application, by `applicationID`.
    pub applications: HashMap<String, Application>,
    /// The `applicationID`s in creation order, so `ListApplications` pages in a
    /// stable order and a `nextToken` resumes where the previous page stopped.
    pub application_order: Vec<String>,
    /// Every source server, by `sourceServerID`.
    pub source_servers: HashMap<String, SourceServer>,
    /// The `sourceServerID`s in registration order, so `DescribeSourceServers` pages
    /// in a stable order and a `nextToken` resumes where the previous page stopped.
    pub source_server_order: Vec<String>,
    /// Every migration job, by `jobID`.
    pub migration_jobs: HashMap<String, MigrationJob>,
    /// The `jobID`s in creation order, so `DescribeJobs` reports them in a stable order
    /// within one creation instant and a `nextToken` resumes where the previous page
    /// stopped.
    pub migration_job_order: Vec<String>,
    /// Every network migration definition, by `networkMigrationDefinitionID`.
    pub network_migration_definitions: HashMap<String, NetworkMigrationDefinition>,
    /// The `networkMigrationDefinitionID`s in creation order, so a listing pages in a
    /// stable order and a `nextToken` resumes where the previous page stopped.
    pub network_migration_definition_order: Vec<String>,
    /// Every network migration execution, by `networkMigrationExecutionID`.
    pub network_migration_executions: HashMap<String, NetworkMigrationExecution>,
    /// The `networkMigrationExecutionID`s in creation order, so a listing pages in a
    /// stable order and a `nextToken` resumes where the previous page stopped.
    pub network_migration_execution_order: Vec<String>,
    /// Every network migration mapping job, by `jobID`.
    pub network_migration_mapping_jobs: HashMap<String, NetworkMigrationMappingJob>,
    /// The `jobID`s in creation order, so a listing pages in a stable order and the
    /// job a retry replays is the last one started.
    pub network_migration_mapping_job_order: Vec<String>,
    /// Every network migration analysis job, by `jobID`.
    pub network_migration_analysis_jobs: HashMap<String, NetworkMigrationAnalysisJob>,
    /// The `jobID`s in creation order, so a listing pages in a stable order and the
    /// job a retry replays is the last one started.
    pub network_migration_analysis_job_order: Vec<String>,
    /// Every network migration mapping update job, by `jobID`.
    pub network_migration_mapping_update_jobs:
        HashMap<String, NetworkMigrationMappingUpdateJob>,
    /// The `jobID`s in creation order, so a listing pages in a stable order and the
    /// job a retry replays is the last one started.
    pub network_migration_mapping_update_job_order: Vec<String>,
    /// Every network migration code generation job, by `jobID`.
    pub network_migration_code_generation_jobs:
        HashMap<String, NetworkMigrationCodeGenerationJob>,
    /// The `jobID`s in creation order, so a listing pages in a stable order and the
    /// job a retry replays is the last one started.
    pub network_migration_code_generation_job_order: Vec<String>,
    /// Every network migration deployer job, by `jobID`.
    pub network_migration_deployer_jobs: HashMap<String, NetworkMigrationDeployerJob>,
    /// The `jobID`s in creation order, so a listing pages in a stable order and the
    /// job a retry replays is the last one started.
    pub network_migration_deployer_job_order: Vec<String>,
    /// Every wave, by `waveID`.
    pub waves: HashMap<String, Wave>,
    /// The `waveID`s in creation order, so `ListWaves` pages in a stable order and a
    /// `nextToken` resumes where the previous page stopped.
    pub wave_order: Vec<String>,
    /// Every connector, by `connectorID`.
    pub connectors: HashMap<String, Connector>,
    /// The `connectorID`s in creation order, so `ListConnectors` pages in a stable
    /// order and a `nextToken` resumes where the previous page stopped.
    pub connector_order: Vec<String>,
    /// Every launch configuration template, by `launchConfigurationTemplateID`.
    pub launch_configuration_templates: HashMap<String, LaunchConfigurationTemplate>,
    /// The `launchConfigurationTemplateID`s in creation order, so a listing reports
    /// them in a stable order.
    pub launch_configuration_template_order: Vec<String>,
    /// Every replication configuration template, by
    /// `replicationConfigurationTemplateID`.
    pub replication_configuration_templates: HashMap<String, ReplicationConfigurationTemplate>,
    /// The `replicationConfigurationTemplateID`s in creation order, so
    /// `DescribeReplicationConfigurationTemplates` pages in a stable order and a
    /// `nextToken` resumes where the previous page stopped.
    pub replication_configuration_template_order: Vec<String>,
    /// Every source action, by `remoteSourceActionID`.
    pub remote_source_actions: HashMap<String, RemoteSourceActionRecord>,
    /// The `remoteSourceActionID`s in creation order, so `ListRemoteSourceActions`
    /// pages in a stable order and a `nextToken` resumes where the previous page
    /// stopped.
    pub remote_source_action_order: Vec<String>,
    /// Every source action job, by `remoteSourceActionJobID`.
    pub remote_source_action_jobs: HashMap<String, RemoteSourceActionJobRecord>,
    /// The `remoteSourceActionJobID`s in start order, so `ListRemoteSourceActionJobs`
    /// pages in a stable order and the latest run of an action on a source server is
    /// the last one recorded.
    pub remote_source_action_job_order: Vec<String>,
    /// Every network migration insight, by `insightID`.
    pub network_migration_insights: HashMap<String, NetworkMigrationInsightRecord>,
    /// The `insightID`s in the order the producers recorded them, so
    /// `ListNetworkMigrationInsights` pages in a stable order and a `nextToken` resumes
    /// where the previous page stopped.
    pub network_migration_insight_order: Vec<String>,
    /// Every import task, by `importID`.
    pub imports: HashMap<String, ImportRecord>,
    /// The `importID`s in the order the imports were started, so `ListImports` pages in a
    /// stable order and a `nextToken` resumes where the previous page stopped.
    pub import_order: Vec<String>,
    /// Every export task, by `exportID`.
    pub exports: HashMap<String, ExportRecord>,
    /// The `exportID`s in the order the exports were started, so `ListExports` pages in a
    /// stable order and a `nextToken` resumes where the previous page stopped.
    pub export_order: Vec<String>,
    /// Every import file enrichment job, by `jobID`.
    pub import_file_enrichments: HashMap<String, ImportFileEnrichmentRecord>,
    /// The `jobID`s in the order the jobs were started, so `ListImportFileEnrichments` pages
    /// in a stable order and a `nextToken` resumes where the previous page stopped.
    pub import_file_enrichment_order: Vec<String>,
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Whether the account `account_id` names is initialized for this service — the gate
    /// every operation whose model declares `UninitializedAccountException` reads.
    ///
    /// The set it reads holds the account this emulator serves, which comes up initialized,
    /// plus every account a concluded `InitializeService` recorded an initialization for: so
    /// an account holding neither is refused — a LINKED account an `accountID` member names,
    /// and any account whose record was taken back out alike. See [`InitializedAccounts`].
    pub fn is_initialized(&self, account_id: &str) -> bool {
        self.initialized_accounts.contains(account_id)
    }

    /// Every application of `account_id`, in creation order.
    pub fn applications_of(&self, account_id: &str) -> Vec<&Application> {
        self.application_order
            .iter()
            .filter_map(|id| self.applications.get(id))
            .filter(|app| app.account_id == account_id)
            .collect()
    }

    /// The application `application_id` names within `account_id`, or `None` — an
    /// application of another account is not visible to this one.
    pub fn application_of(&self, account_id: &str, application_id: &str) -> Option<&Application> {
        self.applications
            .get(application_id)
            .filter(|app| app.account_id == account_id)
    }

    /// The application of `account_id` carrying `name`, compared WITHOUT REGARD TO CASE,
    /// or `None`.
    ///
    /// Within one account an application name identifies the application a caller asked
    /// for, and the identity is case-insensitive: the recorded refusal of a create whose
    /// name differs from a stored application's only in case reports that application, so
    /// two names that differ only in case are one name. The ONE reading of that identity —
    /// `CreateApplication` refuses a name it finds here, and `UpdateApplication` refuses a
    /// rename onto one.
    pub fn application_named(&self, account_id: &str, name: &str) -> Option<&Application> {
        self.applications_of(account_id)
            .into_iter()
            .find(|application| application.name.eq_ignore_ascii_case(name))
    }

    /// Mutable access to the application `application_id` names within `account_id`.
    pub fn application_of_mut(
        &mut self,
        account_id: &str,
        application_id: &str,
    ) -> Option<&mut Application> {
        self.applications
            .get_mut(application_id)
            .filter(|app| app.account_id == account_id)
    }

    /// A fresh `applicationID` no stored application holds.
    pub fn mint_application_id(&self) -> String {
        loop {
            let candidate = mint_id(APPLICATION_ID_PREFIX, APPLICATION_ID_BODY_LEN);
            if !self.applications.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the store is full: either the account already holds
    /// [`APPLICATION_QUOTA`] applications, or the whole store does. Checked before a
    /// create mints anything, so neither the per-account count nor the total can be
    /// grown past the bound by varying the request's `accountID`.
    pub fn application_store_is_full(&self, account_id: &str) -> bool {
        self.applications.len() >= APPLICATION_QUOTA
            || self.applications_of(account_id).len() >= APPLICATION_QUOTA
    }

    /// Whether another account can be marked initialized: the set is bounded by
    /// [`ACCOUNT_QUOTA`], and an account already in it always can.
    pub fn can_initialize(&self, account_id: &str) -> bool {
        self.initialized_accounts.contains(account_id)
            || self.initialized_accounts.len() < ACCOUNT_QUOTA
    }

    /// Record `account_id` as initialized, and answer whether the store now holds it.
    ///
    /// The check and the write under ONE borrow of the store, so the bound holds however
    /// many initializations are in flight: a caller that checks
    /// [`Self::can_initialize`] before doing the work an initialization needs still
    /// records the account through this, and the keyspace cannot be grown past
    /// [`ACCOUNT_QUOTA`] by two calls that both passed that earlier check. Recording an
    /// account already in the set changes nothing and answers `true`.
    pub fn initialize_account(&mut self, account_id: &str) -> bool {
        if !self.can_initialize(account_id) {
            return false;
        }
        self.initialized_accounts.insert(account_id.to_string());
        true
    }

    /// Store a newly created application, remembering its place in creation order.
    ///
    /// Answers whether it was stored: callers check
    /// [`Self::application_store_is_full`] first, and a store already at
    /// [`APPLICATION_QUOTA`] refuses rather than growing past the bound, so a dropped
    /// write is never silent. Re-storing an id the map already holds keeps its place
    /// in the creation order rather than duplicating it.
    pub fn insert_application(&mut self, application: Application) -> bool {
        let known = self.applications.contains_key(&application.application_id);
        if !known && self.applications.len() >= APPLICATION_QUOTA {
            return false;
        }
        if !known {
            self.application_order
                .push(application.application_id.clone());
        }
        self.applications
            .insert(application.application_id.clone(), application);
        true
    }

    /// Drop one of `account_id`'s applications from the store and from the creation
    /// order, answering the removed record.
    ///
    /// The account key is REQUIRED, exactly as it is on every read accessor above: the
    /// `applications` map is keyed by id alone, so a removal that took only the
    /// request-controlled `applicationID` could destroy another account's record.
    /// `None` (nothing removed) when the id names no application of this account.
    pub fn remove_application(
        &mut self,
        account_id: &str,
        application_id: &str,
    ) -> Option<Application> {
        self.application_of(account_id, application_id)?;
        self.application_order.retain(|id| id != application_id);
        self.applications.remove(application_id)
    }

    /// Record `archived` as the archival status of one of `account_id`'s applications,
    /// answering its record as the model's `Application` shape.
    ///
    /// Archival is a single-valued property of the application record, so this is the
    /// ONE place it moves: an application whose status already is what the call asks for
    /// is not touched at all, so neither its status nor its
    /// `lastModifiedDateTime` moves, and a record whose status this changed carries `at`
    /// as the instant it was last modified. `None` (nothing written) when the id names no
    /// application of this account.
    ///
    /// The aggregated progress of an application follows its archival status (see
    /// [`AggregatedStatus::archival_recorded`]), so it is recorded here too: a read of the
    /// application never has to derive the progress a write did not store.
    pub fn set_application_archived(
        &mut self,
        account_id: &str,
        application_id: &str,
        archived: bool,
        at: &str,
    ) -> Option<CreateApplicationOutput> {
        let application = self.application_of_mut(account_id, application_id)?;
        if application.is_archived() != archived {
            application.archival_status = Some(archived);
            application.last_modified_date_time = at.to_string();
            // Archival is what the aggregated progress of an application follows, so the
            // status moves with it in the same place.
            application.aggregated_status.archival_recorded(archived, at);
        }
        Some(application.to_shape())
    }

    /// Every source server of `account_id`, in registration order.
    pub fn source_servers_of(&self, account_id: &str) -> Vec<&SourceServer> {
        self.source_server_order
            .iter()
            .filter_map(|id| self.source_servers.get(id))
            .filter(|server| server.account_id == account_id)
            .collect()
    }

    /// The source server `source_server_id` names within `account_id`, or `None` — a
    /// source server of another account is not visible to this one.
    pub fn source_server_of(
        &self,
        account_id: &str,
        source_server_id: &str,
    ) -> Option<&SourceServer> {
        self.source_servers
            .get(source_server_id)
            .filter(|server| server.account_id == account_id)
    }

    /// [`Self::source_server_of`], for a write: the record of this account, so what a
    /// write stores is what every later reader of the same store reports. A source
    /// server of another account stays invisible here too.
    pub fn source_server_of_mut(
        &mut self,
        account_id: &str,
        source_server_id: &str,
    ) -> Option<&mut SourceServer> {
        self.source_servers
            .get_mut(source_server_id)
            .filter(|server| server.account_id == account_id)
    }

    /// The source server of `account_id` the ARN `arn` addresses, or `None`.
    ///
    /// An operation that names a source server by ARN addresses the resource the ARN's
    /// own resource segment names (`source-server/<sourceServerID>`), read in the
    /// account the request acts on — so an ARN of another account's server resolves to
    /// nothing here, exactly as its id would.
    pub fn source_server_by_arn(&self, account_id: &str, arn: &str) -> Option<&SourceServer> {
        self.source_server_of(account_id, arn_resource_id(arn)?)
    }

    /// A fresh `sourceServerID` no stored source server holds.
    pub fn mint_source_server_id(&self) -> String {
        loop {
            let candidate = mint_id(SOURCE_SERVER_ID_PREFIX, SOURCE_SERVER_ID_BODY_LEN);
            if !self.source_servers.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the source-server store is full: either the account already holds
    /// [`SOURCE_SERVER_QUOTA`] source servers, or the whole store does.
    pub fn source_server_store_is_full(&self, account_id: &str) -> bool {
        self.source_servers.len() >= SOURCE_SERVER_QUOTA
            || self.source_servers_of(account_id).len() >= SOURCE_SERVER_QUOTA
    }

    /// Record `replication_type` as the replication type of the source server
    /// `source_server_id` names within `account_id`, answering the record the store now
    /// holds — or `None` when the account holds no such server.
    ///
    /// The lookup and the write happen in one place under one lock, so a caller reports a
    /// success only for a record this store holds, and every later reader of the same
    /// store reports the value written here.
    pub fn set_source_server_replication_type(
        &mut self,
        account_id: &str,
        source_server_id: &str,
        replication_type: &str,
    ) -> Option<UpdateSourceServerReplicationTypeOutput> {
        let server = self.source_server_of_mut(account_id, source_server_id)?;
        server.replication_type = Some(replication_type.to_string());
        Some(server.to_replication_type_shape())
    }

    /// Store a source server, remembering its place in registration order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does:
    /// a store already at [`SOURCE_SERVER_QUOTA`] refuses rather than growing past the
    /// bound, and re-storing a known id keeps its place in the registration order
    /// rather than duplicating it.
    pub fn insert_source_server(&mut self, server: SourceServer) -> bool {
        let known = self.source_servers.contains_key(&server.source_server_id);
        if !known && self.source_servers.len() >= SOURCE_SERVER_QUOTA {
            return false;
        }
        if !known {
            self.source_server_order
                .push(server.source_server_id.clone());
        }
        self.source_servers
            .insert(server.source_server_id.clone(), server);
        true
    }

    /// Every network migration definition of `account_id`, in creation order.
    pub fn network_migration_definitions_of(
        &self,
        account_id: &str,
    ) -> Vec<&NetworkMigrationDefinition> {
        self.network_migration_definition_order
            .iter()
            .filter_map(|id| self.network_migration_definitions.get(id))
            .filter(|definition| definition.account_id == account_id)
            .collect()
    }

    /// The network migration definition `definition_id` names within `account_id`, or
    /// `None` — a definition of another account is not visible to this one.
    pub fn network_migration_definition_of(
        &self,
        account_id: &str,
        definition_id: &str,
    ) -> Option<&NetworkMigrationDefinition> {
        self.network_migration_definitions
            .get(definition_id)
            .filter(|definition| definition.account_id == account_id)
    }

    /// [`Self::network_migration_definition_of`], for a write: the record of this
    /// account, so what an update stores is what every reader of the same store reports
    /// afterwards. A definition of another account stays invisible here too.
    pub fn network_migration_definition_of_mut(
        &mut self,
        account_id: &str,
        definition_id: &str,
    ) -> Option<&mut NetworkMigrationDefinition> {
        self.network_migration_definitions
            .get_mut(definition_id)
            .filter(|definition| definition.account_id == account_id)
    }

    /// A fresh `networkMigrationDefinitionID` no stored definition holds.
    pub fn mint_network_migration_definition_id(&self) -> String {
        loop {
            let candidate = mint_id(
                NETWORK_MIGRATION_DEFINITION_ID_PREFIX,
                NETWORK_MIGRATION_DEFINITION_ID_BODY_LEN,
            );
            if !self.network_migration_definitions.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the network-migration-definition store is full: either the account
    /// already holds [`NETWORK_MIGRATION_DEFINITION_QUOTA`] definitions, or the whole
    /// store does. Checked before a create mints anything, so neither the per-account
    /// count nor the total can be grown past the bound.
    pub fn network_migration_definition_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_definitions.len() >= NETWORK_MIGRATION_DEFINITION_QUOTA
            || self.network_migration_definitions_of(account_id).len()
                >= NETWORK_MIGRATION_DEFINITION_QUOTA
    }

    /// Store a network migration definition, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`NETWORK_MIGRATION_DEFINITION_QUOTA`] refuses rather than
    /// growing past the bound, and re-storing a known id keeps its place in the
    /// creation order rather than duplicating it.
    pub fn insert_network_migration_definition(
        &mut self,
        definition: NetworkMigrationDefinition,
    ) -> bool {
        let known = self
            .network_migration_definitions
            .contains_key(&definition.network_migration_definition_id);
        if !known && self.network_migration_definitions.len() >= NETWORK_MIGRATION_DEFINITION_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_definition_order
                .push(definition.network_migration_definition_id.clone());
        }
        self.network_migration_definitions.insert(
            definition.network_migration_definition_id.clone(),
            definition,
        );
        true
    }

    /// Drop one of `account_id`'s network migration definitions from the store and from
    /// the creation order, together with the metadata recorded UNDER it — the executions
    /// of that definition and the jobs those executions ran — answering the removed
    /// record.
    ///
    /// The account key is REQUIRED, exactly as it is on every accessor above: the
    /// `network_migration_definitions` map is keyed by id alone, so a removal that took
    /// only the request-controlled `networkMigrationDefinitionID` could destroy another
    /// account's record. `None` (nothing removed) when the id names no definition of this
    /// account, and then nothing under it is touched either.
    pub fn remove_network_migration_definition(
        &mut self,
        account_id: &str,
        definition_id: &str,
    ) -> Option<NetworkMigrationDefinition> {
        self.network_migration_definition_of(account_id, definition_id)?;

        // The jobs of the definition's executions, then those executions, then the
        // definition itself: nothing stays addressable under a record this store no
        // longer holds.
        let jobs: Vec<String> = self
            .network_migration_mapping_jobs
            .values()
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in &jobs {
            self.network_migration_mapping_jobs.remove(job_id);
        }
        self.network_migration_mapping_job_order
            .retain(|id| !jobs.contains(id));

        let analyses: Vec<String> = self
            .network_migration_analysis_jobs
            .values()
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in &analyses {
            self.network_migration_analysis_jobs.remove(job_id);
        }
        self.network_migration_analysis_job_order
            .retain(|id| !analyses.contains(id));

        self.remove_network_migration_mapping_update_jobs_of(account_id, definition_id);

        self.remove_network_migration_code_generation_jobs_of(account_id, definition_id);

        self.remove_network_migration_deployer_jobs_of(account_id, definition_id);

        let executions: Vec<String> = self
            .network_migration_executions
            .values()
            .filter(|execution| {
                execution.account_id == account_id
                    && execution.network_migration_definition_id == definition_id
            })
            .map(|execution| execution.network_migration_execution_id.clone())
            .collect();
        for execution_id in &executions {
            self.network_migration_executions.remove(execution_id);
        }
        self.network_migration_execution_order
            .retain(|id| !executions.contains(id));

        self.network_migration_definition_order
            .retain(|id| id != definition_id);
        self.network_migration_definitions.remove(definition_id)
    }

    /// Every execution recorded under the definition `definition_id` names within
    /// `account_id`, in creation order. An execution of another account, or of another
    /// definition, is not part of this selection.
    pub fn network_migration_executions_of(
        &self,
        account_id: &str,
        definition_id: &str,
    ) -> Vec<&NetworkMigrationExecution> {
        self.network_migration_execution_order
            .iter()
            .filter_map(|id| self.network_migration_executions.get(id))
            .filter(|execution| {
                execution.account_id == account_id
                    && execution.network_migration_definition_id == definition_id
            })
            .collect()
    }

    /// The execution `execution_id` names under the definition `definition_id` within
    /// `account_id`, or `None` — an execution of another account, or of another
    /// definition, is not visible here.
    pub fn network_migration_execution_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Option<&NetworkMigrationExecution> {
        self.network_migration_executions
            .get(execution_id)
            .filter(|execution| {
                execution.account_id == account_id
                    && execution.network_migration_definition_id == definition_id
            })
    }

    /// [`Self::network_migration_execution_of`], for a write: the record of this
    /// account and definition, so what a start stores is what every reader of the same
    /// store reports afterwards.
    pub fn network_migration_execution_of_mut(
        &mut self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Option<&mut NetworkMigrationExecution> {
        self.network_migration_executions
            .get_mut(execution_id)
            .filter(|execution| {
                execution.account_id == account_id
                    && execution.network_migration_definition_id == definition_id
            })
    }

    /// A fresh `networkMigrationExecutionID` no stored execution holds: 32 `[0-9a-f]`
    /// characters grouped 8-4-4-4-12, as the model's `NetworkMigrationExecutionID`
    /// pattern requires.
    pub fn mint_network_migration_execution_id(&self) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if !self.network_migration_executions.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the network-migration-execution store is full: either the account
    /// already holds [`NETWORK_MIGRATION_EXECUTION_QUOTA`] executions, or the whole
    /// store does. Checked before anything mints an execution, so neither the
    /// per-account count nor the total can be grown past the bound.
    pub fn network_migration_execution_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_executions.len() >= NETWORK_MIGRATION_EXECUTION_QUOTA
            || self
                .network_migration_executions
                .values()
                .filter(|execution| execution.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_EXECUTION_QUOTA
    }

    /// Store a network migration execution, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`NETWORK_MIGRATION_EXECUTION_QUOTA`] refuses rather than
    /// growing past the bound, and re-storing a known id keeps its place in the creation
    /// order rather than duplicating it.
    pub fn insert_network_migration_execution(
        &mut self,
        execution: NetworkMigrationExecution,
    ) -> bool {
        let known = self
            .network_migration_executions
            .contains_key(&execution.network_migration_execution_id);
        if !known && self.network_migration_executions.len() >= NETWORK_MIGRATION_EXECUTION_QUOTA {
            return false;
        }
        if !known {
            self.network_migration_execution_order
                .push(execution.network_migration_execution_id.clone());
        }
        self.network_migration_executions.insert(
            execution.network_migration_execution_id.clone(),
            execution,
        );
        true
    }

    /// Which record of `account_id` carries `resource_arn` as its own ARN, or `None`
    /// when no record of this account does.
    ///
    /// The tag operations address a resource by the ARN it was created with rather than
    /// by a typed id, so the resolution is over the ARN every taggable record stores:
    /// applications, source servers, network migration definitions, waves and
    /// connectors — the kinds this store mints an ARN for. An ARN is compared whole, so
    /// one naming another Region, another vendor or another resource kind matches
    /// nothing, and a record of another account is not this one's to read or write.
    fn taggable_resource(&self, account_id: &str, resource_arn: &str) -> Option<TaggableResource> {
        if let Some(application) = self
            .applications
            .values()
            .find(|app| app.account_id == account_id && app.arn == resource_arn)
        {
            return Some(TaggableResource::Application(
                application.application_id.clone(),
            ));
        }
        if let Some(server) = self
            .source_servers
            .values()
            .find(|server| server.account_id == account_id && server.arn == resource_arn)
        {
            return Some(TaggableResource::SourceServer(
                server.source_server_id.clone(),
            ));
        }
        if let Some(definition) = self.network_migration_definitions.values().find(|definition| {
            definition.account_id == account_id && definition.arn == resource_arn
        }) {
            return Some(TaggableResource::NetworkMigrationDefinition(
                definition.network_migration_definition_id.clone(),
            ));
        }
        if let Some(wave) = self
            .waves
            .values()
            .find(|wave| wave.account_id == account_id && wave.arn == resource_arn)
        {
            return Some(TaggableResource::Wave(wave.wave_id.clone()));
        }
        self.connectors
            .values()
            .find(|connector| connector.account_id == account_id && connector.arn == resource_arn)
            .map(|connector| TaggableResource::Connector(connector.connector_id.clone()))
    }

    /// The tags the resource `resource_arn` names within `account_id` carries, or
    /// `None` when the account holds no resource under that ARN.
    ///
    /// One map per resource: the same one the resource's own reader reports, so a tag
    /// write is visible through both.
    pub fn resource_tags(
        &self,
        account_id: &str,
        resource_arn: &str,
    ) -> Option<&BTreeMap<String, String>> {
        match self.taggable_resource(account_id, resource_arn)? {
            TaggableResource::Application(id) => self.applications.get(&id).map(|app| &app.tags),
            TaggableResource::SourceServer(id) => {
                self.source_servers.get(&id).map(|server| &server.tags)
            }
            TaggableResource::NetworkMigrationDefinition(id) => self
                .network_migration_definitions
                .get(&id)
                .map(|definition| &definition.configuration.tags),
            TaggableResource::Wave(id) => self.waves.get(&id).map(|wave| &wave.tags),
            TaggableResource::Connector(id) => {
                self.connectors.get(&id).map(|connector| &connector.tags)
            }
        }
    }

    /// [`Self::resource_tags`], for a tag write: the resource's own map, so an added or
    /// removed pair is the one its reader reports afterwards.
    pub fn resource_tags_mut(
        &mut self,
        account_id: &str,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        match self.taggable_resource(account_id, resource_arn)? {
            TaggableResource::Application(id) => {
                self.applications.get_mut(&id).map(|app| &mut app.tags)
            }
            TaggableResource::SourceServer(id) => self
                .source_servers
                .get_mut(&id)
                .map(|server| &mut server.tags),
            TaggableResource::NetworkMigrationDefinition(id) => self
                .network_migration_definitions
                .get_mut(&id)
                .map(|definition| &mut definition.configuration.tags),
            TaggableResource::Wave(id) => self.waves.get_mut(&id).map(|wave| &mut wave.tags),
            TaggableResource::Connector(id) => self
                .connectors
                .get_mut(&id)
                .map(|connector| &mut connector.tags),
        }
    }
}

/// Which record an ARN a tag operation named resolves to: the kind, and the id that
/// kind's map is keyed by.
///
/// The id rather than a borrow, so the same resolution serves a read and a write of the
/// record's tag map.
#[derive(Debug)]
enum TaggableResource {
    Application(String),
    SourceServer(String),
    NetworkMigrationDefinition(String),
    Wave(String),
    Connector(String),
}

/// One stored network migration execution: the run of a network migration definition
/// through the mapping, code-generation, deployment and analysis stages, as whatever
/// started it recorded it. `ListNetworkMigrationExecutions` reports these members and
/// NOTHING it computes per read, so two reads of an unchanged execution answer the same
/// record.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationExecution {
    pub network_migration_execution_id: String,
    /// The definition this execution runs: the `networkMigrationDefinitionID` a listing
    /// selects executions by.
    pub network_migration_definition_id: String,
    /// The account the execution lives in, so one account's executions are never
    /// another's to read.
    pub account_id: String,
    /// One of the model's `ExecutionStatus` values (`PENDING`, `STARTED`, `SUCCEEDED`,
    /// `FAILED`), or absent while nothing has set one. While a stage's work is in
    /// flight this is `STARTED` and [`Self::work_due_at`] says when it is owed to be
    /// `SUCCEEDED`, so what a read reports is [`Self::reported_status`] rather than this
    /// member alone.
    pub status: Option<String>,
    /// One of the model's `ExecutionStage` values, or absent while nothing has set one.
    pub stage: Option<String>,
    /// One of the model's `ExecutionStageActivity` values, or absent while nothing has
    /// set one.
    pub activity: Option<String>,
    pub created_at: Option<::std::time::SystemTime>,
    pub updated_at: Option<::std::time::SystemTime>,
    /// The instant the work the execution's current stage started is due to have
    /// finished, set by [`Self::start_stage`]; `None` for an execution nothing has
    /// started. Until then the run is `STARTED`, from then on it has `SUCCEEDED`, so the
    /// status follows the clock without a read having to move it on and two reads at the
    /// same instant answer the same status.
    pub work_due_at: Option<::std::time::SystemTime>,
    pub tags: BTreeMap<String, String>,
}

impl NetworkMigrationExecution {
    /// The execution a definition is staged with: minted under `definition_id` in
    /// `account_id`, waiting in [`EXECUTION_STATUS_PENDING`] at the pipeline's first
    /// stage ([`EXECUTION_STAGE_MAPPING`]), whose activity
    /// ([`EXECUTION_ACTIVITY_MAPPING`]) it reports: an execution carries the activity of
    /// the stage it is at, so a read of a staged execution reports the first stage's
    /// activity rather than a missing member.
    pub fn staged(
        execution_id: String,
        definition_id: &str,
        account_id: &str,
        at: ::std::time::SystemTime,
    ) -> Self {
        Self {
            network_migration_execution_id: execution_id,
            network_migration_definition_id: definition_id.to_string(),
            account_id: account_id.to_string(),
            status: Some(EXECUTION_STATUS_PENDING.to_string()),
            stage: Some(EXECUTION_STAGE_MAPPING.to_string()),
            activity: Some(EXECUTION_ACTIVITY_MAPPING.to_string()),
            // One instant for both: nothing has moved the execution on since it was
            // staged.
            created_at: Some(at),
            updated_at: Some(at),
            // Nothing has started a stage of it, so no completion is owed.
            work_due_at: None,
            tags: BTreeMap::new(),
        }
    }

    /// Record that `activity` has started at `stage`: the execution is running from
    /// `at`, which is also when it was last updated, and the work that stage runs is due
    /// to have finished at `due_at`.
    ///
    /// What a `Start*` operation of the pipeline leaves on the execution it acts on, so
    /// a later read reports the stage and the activity that operation started rather
    /// than the staged `PENDING` the definition's create left — and reports the run as
    /// having succeeded once the clock passes `due_at`.
    pub fn start_stage(
        &mut self,
        stage: &str,
        activity: &str,
        at: ::std::time::SystemTime,
        due_at: ::std::time::SystemTime,
    ) {
        self.status = Some(EXECUTION_STATUS_STARTED.to_string());
        self.stage = Some(stage.to_string());
        self.activity = Some(activity.to_string());
        self.updated_at = Some(at);
        self.work_due_at = Some(due_at);
    }

    /// The `status` a read reports at `now`: the stored status, except that an execution
    /// whose current stage's work is due to have finished reports
    /// [`EXECUTION_STATUS_SUCCEEDED`].
    ///
    /// Read from the stored instants rather than written by a timer, exactly as a job's
    /// own status is: no read has to move it on, and two reads at the same instant answer
    /// the same status.
    pub fn reported_status(&self, now: ::std::time::SystemTime) -> Option<String> {
        match self.work_due_at {
            Some(due_at) if now >= due_at => Some(EXECUTION_STATUS_SUCCEEDED.to_string()),
            _ => self.status.clone(),
        }
    }

    /// The `tags` member: the execution's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// This execution as the model's `NetworkMigrationExecution` structure — the shape
    /// `ListNetworkMigrationExecutions` lists — as of `now`, which is what the status it
    /// reports is read against ([`Self::reported_status`]).
    pub fn to_shape(&self, now: ::std::time::SystemTime) -> NetworkMigrationExecutionShape {
        NetworkMigrationExecutionShape {
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            status: self.reported_status(now),
            stage: self.stage.clone(),
            activity: self.activity.clone(),
            created_at: self.created_at.map(to_date_time),
            updated_at: self.updated_at.map(to_date_time),
            tags: self.tags_shape(),
        }
    }
}

/// One stored source server: the modelled `SourceServer` record, as whatever
/// registered the server (an agent installation, a vCenter discovery, an import)
/// stored it. `DescribeSourceServers` reports these members and NOTHING it computes
/// per read, so two reads of an unchanged server answer the same record.
#[derive(Debug, Clone, Default)]
pub struct SourceServer {
    pub source_server_id: String,
    pub arn: String,
    /// The account the source server lives in (the registering request's `accountID`,
    /// or the emulator's own account when it named none).
    pub account_id: String,
    pub is_archived: bool,
    pub tags: BTreeMap<String, String>,
    /// One of the model's `ReplicationType` values (`AGENT_BASED`,
    /// `SNAPSHOT_SHIPPING`), or absent while nothing has set one.
    pub replication_type: Option<String>,
    /// The server's `LifeCycle`, whose `state` is one of the model's `LifeCycleState`
    /// values (`STOPPED`, `NOT_READY`, `READY_FOR_TEST`, `TESTING`,
    /// `READY_FOR_CUTOVER`, `CUTTING_OVER`, `CUTOVER`, `DISCONNECTED`, `DISCOVERED`,
    /// `PENDING_INSTALLATION`).
    pub life_cycle: Option<LifeCycle>,
    pub data_replication_info: Option<DataReplicationInfo>,
    pub source_properties: Option<SourceProperties>,
    pub launched_instance: Option<LaunchedInstance>,
    pub connector_action: Option<SourceServerConnectorAction>,
    /// The application this server is associated with, once something associated it.
    pub application_id: Option<String>,
    pub user_provided_id: Option<String>,
    pub fqdn_for_action_framework: Option<String>,
    /// The vCenter client that discovered the server, when one did.
    pub vcenter_client_id: Option<String>,
    /// The volume defaults this server's launches are configured from, once something
    /// wrote them; a server nothing has written them for is launched under the
    /// service's own ([`LaunchConfigurationDefaults`]).
    pub launch_configuration_defaults: Option<LaunchConfigurationDefaults>,
    /// The post-migration custom actions this server runs, by `actionID` — what
    /// `PutSourceServerAction` writes and `ListSourceServerActions` reports. Keyed by
    /// the id within the server, so a write under an id the server holds replaces that
    /// action rather than adding a second one under the same id. Bounded by
    /// [`SOURCE_SERVER_ACTION_QUOTA`].
    pub post_migration_actions: BTreeMap<String, SourceServerActionRecord>,
}

impl SourceServer {
    /// The server's `lifeCycle.state`, or `None` while it carries no life cycle — the
    /// value the `lifeCycleStates` filter selects on.
    pub fn life_cycle_state(&self) -> Option<&str> {
        self.life_cycle
            .as_ref()
            .and_then(|life_cycle| life_cycle.state.as_deref())
    }

    /// The `tags` member: the server's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// This server as the model's `SourceServer` structure — the shape
    /// `DescribeSourceServers` lists.
    pub fn to_shape(&self) -> UpdateSourceServerOutput {
        UpdateSourceServerOutput {
            source_server_id: Some(self.source_server_id.clone()),
            arn: Some(self.arn.clone()),
            is_archived: Some(self.is_archived),
            tags: self.tags_shape(),
            launched_instance: self.launched_instance.clone(),
            data_replication_info: self.data_replication_info.clone(),
            life_cycle: self.life_cycle.clone(),
            source_properties: self.source_properties.clone(),
            replication_type: self.replication_type.clone(),
            vcenter_client_id: self.vcenter_client_id.clone(),
            application_id: self.application_id.clone(),
            user_provided_id: self.user_provided_id.clone(),
            fqdn_for_action_framework: self.fqdn_for_action_framework.clone(),
            connector_action: self.connector_action.clone(),
        }
    }

    /// This server as `UpdateSourceServerReplicationType`'s answer.
    ///
    /// The SAME modelled `SourceServer` record [`SourceServer::to_shape`] reports
    /// (`smithy_query(query="operation",operation="UpdateSourceServerReplicationType")`:
    /// `output_shape` `SourceServer`), rendered into the structure that operation's output
    /// is generated as — so a write answers the whole record the store holds, exactly as a
    /// later read of it does.
    pub fn to_replication_type_shape(&self) -> UpdateSourceServerReplicationTypeOutput {
        let UpdateSourceServerOutput {
            source_server_id,
            arn,
            is_archived,
            tags,
            launched_instance,
            data_replication_info,
            life_cycle,
            source_properties,
            replication_type,
            vcenter_client_id,
            application_id,
            user_provided_id,
            fqdn_for_action_framework,
            connector_action,
        } = self.to_shape();
        UpdateSourceServerReplicationTypeOutput {
            source_server_id,
            arn,
            is_archived,
            tags,
            launched_instance,
            data_replication_info,
            life_cycle,
            source_properties,
            replication_type,
            vcenter_client_id,
            application_id,
            user_provided_id,
            fqdn_for_action_framework,
            connector_action,
        }
    }
}

/// One stored application: everything `CreateApplication`, `ListApplications` and
/// `UpdateApplication` report, so a read never computes a value a write did not store.
#[derive(Debug, Clone, Default)]
pub struct Application {
    pub application_id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The archival status the service has RECORDED for this application: `Some(true)`
    /// once an archive recorded one, `Some(false)` once an unarchive did, and `None`
    /// while nothing has — the state a create leaves it in, because creating an
    /// application records no archival status.
    ///
    /// Read it as a status through [`Application::is_archived`]: an application nothing
    /// has archived is not archived.
    pub archival_status: Option<bool>,
    pub aggregated_status: AggregatedStatus,
    pub creation_date_time: String,
    pub last_modified_date_time: String,
    pub tags: BTreeMap<String, String>,
    /// The wave this application belongs to, which `AssociateApplications` records and
    /// `DisassociateApplications` clears; `None` while it is in no wave.
    pub wave_id: Option<String>,
    /// The account the application lives in (the request's `accountID`, or the
    /// emulator's own account when the request names none).
    pub account_id: String,
    /// The source servers associated with the application; its size is the
    /// `totalSourceServers` the aggregated status reports.
    pub source_server_ids: BTreeSet<String>,
}

impl Application {
    /// Whether this application IS archived: the recorded archival status, and not
    /// archived while nothing has recorded one.
    pub fn is_archived(&self) -> bool {
        self.archival_status.unwrap_or(false)
    }

    /// This application's `ApplicationAggregatedStatus`. `totalSourceServers` is the
    /// size of [`Application::source_server_ids`] rather than a second stored counter,
    /// so the count and the set can never disagree.
    pub fn aggregated_status_shape(&self) -> ApplicationAggregatedStatus {
        ApplicationAggregatedStatus {
            last_update_date_time: Some(self.aggregated_status.last_update_date_time.clone()),
            health_status: self.aggregated_status.health_status_shape(),
            progress_status: self.aggregated_status.progress_status.clone(),
            total_source_servers: self.source_server_ids.len() as i64,
        }
    }

    /// The `tags` member: the application's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// This application as the model's `Application` structure — the shape every READ of
    /// it reports (`ListApplications`, `UpdateApplication`, `ArchiveApplication`); the
    /// answer to the create that minted it is [`Application::to_created_shape`].
    pub fn to_shape(&self) -> CreateApplicationOutput {
        CreateApplicationOutput {
            application_id: Some(self.application_id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            is_archived: Some(self.is_archived()),
            application_aggregated_status: Some(self.aggregated_status_shape()),
            creation_date_time: Some(self.creation_date_time.clone()),
            last_modified_date_time: Some(self.last_modified_date_time.clone()),
            tags: self.tags_shape(),
            wave_id: self.wave_id.clone(),
        }
    }

    /// This application as the answer to the call that CREATED it.
    ///
    /// The record as the create wrote it, which is [`Application::to_shape`] except for
    /// `isArchived`: a create records no archival status, and the member is a modelled
    /// `Boolean` with no default, so the create's answer carries no archival status at
    /// all rather than reporting one it did not record. Every READ of the application
    /// reports its status, which is not archived until an archive records otherwise.
    pub fn to_created_shape(&self) -> CreateApplicationOutput {
        CreateApplicationOutput {
            is_archived: self.archival_status,
            ..self.to_shape()
        }
    }
}

/// The stored half of `ApplicationAggregatedStatus`. `totalSourceServers` is NOT
/// stored — see [`Application::aggregated_status_shape`].
#[derive(Debug, Clone)]
pub struct AggregatedStatus {
    pub last_update_date_time: String,
    /// The health of the source servers this status aggregates: one of the model's
    /// `ApplicationHealthStatus` / `WaveHealthStatus` values (`HEALTHY`, `LAGGING`,
    /// `ERROR`).
    ///
    /// A VALUE and never an absence: a resource aggregating no unhealthy source server
    /// is healthy rather than of unknown health, so the record carries a health from the
    /// moment it is created and no read of it has a missing member to report.
    pub health_status: String,
    /// One of the model's `ApplicationProgressStatus` values (`NOT_STARTED`,
    /// `IN_PROGRESS`, `COMPLETED`).
    pub progress_status: Option<String>,
}

/// A status nothing has reported anything about: healthy, since no source server it
/// aggregates has reported a replication problem.
impl Default for AggregatedStatus {
    fn default() -> Self {
        Self {
            last_update_date_time: String::new(),
            health_status: HEALTH_HEALTHY.to_string(),
            progress_status: None,
        }
    }
}

impl AggregatedStatus {
    /// The aggregated status of a resource that has just been created: nothing has
    /// started migrating, and no source server it aggregates has reported a replication
    /// problem.
    ///
    /// The ONE place a fresh status is built, so no create path can leave a member of it
    /// unset for a later read to drop.
    pub fn fresh(last_update_date_time: String) -> Self {
        Self {
            last_update_date_time,
            health_status: HEALTH_HEALTHY.to_string(),
            progress_status: Some(PROGRESS_NOT_STARTED.to_string()),
        }
    }

    /// The `healthStatus` member of the aggregated status, always present: the health
    /// the record carries.
    pub fn health_status_shape(&self) -> Option<String> {
        Some(self.health_status.clone())
    }

    /// Record, as of `at`, the progress the archival status `archived` implies for the
    /// resource this status aggregates.
    ///
    /// Archiving an application is the end of migrating it, so its aggregated progress is
    /// complete; bringing it back makes its progress again the one its source servers
    /// imply, and a source server starts migrating only when something starts it.
    pub fn archival_recorded(&mut self, archived: bool, at: &str) {
        self.progress_status = Some(
            if archived {
                PROGRESS_COMPLETED
            } else {
                PROGRESS_NOT_STARTED
            }
            .to_string(),
        );
        self.last_update_date_time = at.to_string();
    }
}

/// The health of a resource none of whose source servers reports a replication problem.
/// The model's `ApplicationHealthStatus` and `WaveHealthStatus` both declare `HEALTHY`,
/// `LAGGING` and `ERROR`, so the same value serves an application and a wave.
pub const HEALTH_HEALTHY: &str = "HEALTHY";

/// The `ApplicationProgressStatus` of an application nothing has started migrating —
/// the state every application is created in.
pub const PROGRESS_NOT_STARTED: &str = "NOT_STARTED";

/// The `ApplicationProgressStatus` of an application there is nothing left to migrate
/// for — the state archiving it leaves it in.
pub const PROGRESS_COMPLETED: &str = "COMPLETED";

/// Everything a caller supplies about a network migration definition: the members
/// `CreateNetworkMigrationDefinition` stores and an update replaces.
///
/// Held apart from the minted id, the ARN and the timestamps so a create can tell an
/// `@idempotent` replay — a request whose every member equals a stored definition's —
/// from a request for a new definition. The operation models no idempotency token, so
/// the request's own members are the only thing a replay can be recognised by.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationDefinitionConfiguration {
    pub name: String,
    pub description: Option<String>,
    pub source_configurations: Vec<SourceConfiguration>,
    /// One of the model's `DefinitionType` values (`MIGRATION`, `NEW_NETWORK`): what
    /// the caller named, or [`DEFAULT_DEFINITION_TYPE`] for a request that named none.
    pub definition_type: Option<String>,
    pub target_s3_configuration: TargetS3Configuration,
    pub target_network: TargetNetwork,
    /// One of the model's `TargetDeployment` values (`SINGLE_ACCOUNT`,
    /// `MULTI_ACCOUNT`), resolved by [`Self::with_service_defaults`] for a request that
    /// named none ([`DEFAULT_TARGET_DEPLOYMENT`]).
    pub target_deployment: Option<String>,
    /// One of the model's `VpcProvisioningStrategy` values (`CREATE_NEW`,
    /// `USE_EXISTING`), resolved by [`Self::with_service_defaults`] for a request that
    /// named none.
    pub vpc_provisioning_strategy: Option<String>,
    pub cidr_mappings: Vec<CidrMapping>,
    /// Stored sorted, so the tags a read reports are in one stable order.
    pub tags: BTreeMap<String, String>,
    /// Stored sorted, for the same reason as [`Self::tags`].
    pub scope_tags: BTreeMap<String, String>,
}

impl NetworkMigrationDefinitionConfiguration {
    /// This configuration with the settings the service maintains a value for resolved:
    /// `definitionType`, `vpcProvisioningStrategy` and `targetDeployment` are optional on the
    /// request, so one the caller named none for takes the service's own value
    /// ([`DEFAULT_DEFINITION_TYPE`], [`DEFAULT_VPC_PROVISIONING_STRATEGY`],
    /// [`DEFAULT_TARGET_DEPLOYMENT`]).
    ///
    /// The target network's service-provisioned subnets are NOT among them: they are handed
    /// out of the space they come from rather than defaulted to one value
    /// (`state/target_network_cidrs.rs`).
    ///
    /// Applied where a definition is CREATED, so the stored record carries the setting
    /// the definition is maintained under rather than the absence the request left: every
    /// later read reports it, an update that does not name it keeps it, and a create whose
    /// members equal a stored definition's is recognised as the `@idempotent` replay it is
    /// whether or not it spelled the resolved value out.
    pub fn with_service_defaults(mut self) -> Self {
        self.definition_type
            .get_or_insert_with(|| DEFAULT_DEFINITION_TYPE.to_string());
        self.vpc_provisioning_strategy
            .get_or_insert_with(|| DEFAULT_VPC_PROVISIONING_STRATEGY.to_string());
        self.target_deployment
            .get_or_insert_with(|| DEFAULT_TARGET_DEPLOYMENT.to_string());
        self
    }

    /// Whether two configurations carry the same members, member by member.
    ///
    /// The modelled shapes are generated without `PartialEq`, so the comparison is
    /// spelled out here rather than derived; it covers every member of the shape, so a
    /// configuration that differs anywhere is not a match.
    pub fn matches(&self, other: &Self) -> bool {
        self.name == other.name
            && self.description == other.description
            && self.definition_type == other.definition_type
            && self.target_deployment == other.target_deployment
            && self.vpc_provisioning_strategy == other.vpc_provisioning_strategy
            && self.tags == other.tags
            && self.scope_tags == other.scope_tags
            && same_target_s3_configuration(
                &self.target_s3_configuration,
                &other.target_s3_configuration,
            )
            && same_target_network(&self.target_network, &other.target_network)
            && self.source_configurations.len() == other.source_configurations.len()
            && self
                .source_configurations
                .iter()
                .zip(other.source_configurations.iter())
                .all(|(left, right)| same_source_configuration(left, right))
            && self.cidr_mappings.len() == other.cidr_mappings.len()
            && self
                .cidr_mappings
                .iter()
                .zip(other.cidr_mappings.iter())
                .all(|(left, right)| {
                    left.original_cidr == right.original_cidr
                        && left.updated_cidr == right.updated_cidr
                })
    }
}

fn same_target_s3_configuration(
    left: &TargetS3Configuration,
    right: &TargetS3Configuration,
) -> bool {
    left.s3_bucket == right.s3_bucket && left.s3_bucket_owner == right.s3_bucket_owner
}

/// Whether two target networks are the one plan: the caller's own members equal, and each
/// SERVICE-provisioned subnet either equal or one the stored definition was provisioned
/// for a request that named none ([`same_provisioned_cidr`]).
fn same_target_network(stored: &TargetNetwork, requested: &TargetNetwork) -> bool {
    stored.topology == requested.topology
        && stored.inbound_cidr == requested.inbound_cidr
        && same_provisioned_cidr(&stored.outbound_cidr, &requested.outbound_cidr)
        && same_provisioned_cidr(&stored.inspection_cidr, &requested.inspection_cidr)
}

/// Whether a stored service-provisioned subnet is the one `requested` asks for.
///
/// A request that NAMED the subnet asks for exactly that block. A request that named none
/// asks for whatever block the service provisions, so a stored definition that holds one
/// of those blocks is the definition such a request created: the block it was handed is
/// the service's, not part of what the request has to repeat for the retry to be
/// recognised.
fn same_provisioned_cidr(stored: &Option<String>, requested: &Option<String>) -> bool {
    match requested.as_deref() {
        Some(named) => stored.as_deref() == Some(named),
        None => stored
            .as_deref()
            .is_none_or(is_service_provisioned_cidr),
    }
}

fn same_source_configuration(left: &SourceConfiguration, right: &SourceConfiguration) -> bool {
    left.source_environment == right.source_environment
        && left.source_s3_configuration.s3_bucket == right.source_s3_configuration.s3_bucket
        && left.source_s3_configuration.s3_bucket_owner
            == right.source_s3_configuration.s3_bucket_owner
        && left.source_s3_configuration.s3_key == right.source_s3_configuration.s3_key
}

/// One stored network migration definition: the minted id and ARN, the account it
/// lives in, when it was created and last updated, and the caller-supplied
/// configuration. `GetNetworkMigrationDefinition` reports exactly these members and
/// NOTHING it computes per read, so two reads of an unchanged definition answer the
/// same record.
#[derive(Debug, Clone)]
pub struct NetworkMigrationDefinition {
    pub network_migration_definition_id: String,
    pub arn: String,
    /// The account the definition lives in (the emulator's own account: the operation
    /// models no `accountID` member).
    pub account_id: String,
    pub created_at: ::std::time::SystemTime,
    pub updated_at: ::std::time::SystemTime,
    pub configuration: NetworkMigrationDefinitionConfiguration,
}

impl NetworkMigrationDefinition {
    /// The `tags` member: the definition's tag container.
    ///
    /// A definition is addressed by the service's tag API (`TagResource`,
    /// `ListTagsForResource`, `UntagResource` all take its ARN), so the container is part
    /// of the record whether or not it holds entries, and it is reported as the empty map
    /// it then is — the same container `ListTagsForResource` reports for the definition.
    /// `scopeTags` is a setting rather than that container, so it follows the rule every
    /// other optional collection on the record does and stays absent while it is empty.
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.configuration.tags)
    }

    /// The `scopeTags` member: the stored scope tags, or absent when it carries none.
    pub fn scope_tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        map_shape(&self.configuration.scope_tags)
    }

    /// This definition as the model's `NetworkMigrationDefinition` structure — the
    /// output shape every network-migration-definition operation answers with.
    pub fn to_shape(&self) -> CreateNetworkMigrationDefinitionOutput {
        let configuration = &self.configuration;
        CreateNetworkMigrationDefinitionOutput {
            arn: Some(self.arn.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            name: Some(configuration.name.clone()),
            description: configuration.description.clone(),
            source_configurations: list_shape(&configuration.source_configurations),
            definition_type: configuration.definition_type.clone(),
            target_s3_configuration: Some(configuration.target_s3_configuration.clone()),
            target_network: Some(configuration.target_network.clone()),
            target_deployment: configuration.target_deployment.clone(),
            vpc_provisioning_strategy: configuration.vpc_provisioning_strategy.clone(),
            cidr_mappings: list_shape(&configuration.cidr_mappings),
            created_at: Some(to_date_time(self.created_at)),
            updated_at: Some(to_date_time(self.updated_at)),
            tags: self.tags_shape(),
            scope_tags: self.scope_tags_shape(),
        }
    }
}

/// A record's `tags` member: its tag container, always present — the entries it holds,
/// and the empty map when it holds none.
///
/// A `tags` map is the resource's tag container rather than one more optional setting:
/// it exists for every record that carries one, so a reader never has to tell "no tags"
/// from "no tag container". A collection that IS a setting (`scopeTags`,
/// `stagingAreaTags`) keeps the rule every other optional collection follows and stays
/// absent while it is empty — see [`map_shape`].
fn tags_map_shape(
    stored: &BTreeMap<String, String>,
) -> Option<std::collections::HashMap<String, String>> {
    Some(
        stored
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// A stored map as its wire member: the entries, or absent when there are none.
fn map_shape(
    stored: &BTreeMap<String, String>,
) -> Option<std::collections::HashMap<String, String>> {
    if stored.is_empty() {
        None
    } else {
        Some(
            stored
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }
}

/// A stored list as its wire member: the entries, or absent when there are none.
fn list_shape<T: Clone>(stored: &[T]) -> Option<Vec<T>> {
    if stored.is_empty() {
        None
    } else {
        Some(stored.to_vec())
    }
}

/// A stored instant as the model's `Timestamp`, at the granularity this service reports
/// one: whole MILLISECONDS since the epoch.
///
/// Every `Timestamp` member of this model targets `smithy.api#Timestamp` with no
/// `@timestampFormat`, so `restJson1` writes it as an epoch-seconds NUMBER — and the
/// number this service publishes carries the millisecond the instant fell in and nothing
/// finer, whatever resolution the host clock the emulator read happens to have. A client
/// that formats one of these instants therefore reads back exactly the value the service
/// reported, and two records stamped in the same millisecond report the same instant.
///
/// Counted in whole milliseconds rather than through a seconds FLOAT: the conversion is
/// the one arithmetic every reported instant of this service passes through, so it is
/// exact rather than rounded at the end.
pub fn to_date_time(at: ::std::time::SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = match at.duration_since(::std::time::UNIX_EPOCH) {
        Ok(since_epoch) => i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX),
        // An instant before the epoch, which nothing this service stamps is: counted
        // backwards from it rather than saturating at it.
        Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
    };
    ::aws_smithy_types::DateTime::from_millis(since_epoch)
}

/// The account an operation acts on: the request's `accountID` member when it carries
/// one in the modelled shape (exactly 12 ASCII digits), else the emulator's own
/// canonical account.
///
/// The shape check keeps anything else from becoming a store key: the modelled
/// constraint is refused at the boundary before a handler runs, and nothing else may
/// widen the keyspace this state is partitioned by.
pub fn account_key(account_id: Option<&str>) -> String {
    account_id
        .filter(|id| id.len() == 12 && id.bytes().all(|b| b.is_ascii_digit()))
        .map(ToString::to_string)
        .unwrap_or_else(|| ::engine::emulator_account_id().to_string())
}

/// The region a request signed for, which its ARNs carry; [`DEFAULT_REGION`] when the
/// request carries no SigV4 credential scope.
pub fn request_region(parts: &http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of an application: `arn:aws:mgn:<region>:<account>:application/<applicationID>`.
pub fn application_arn(region: &str, application_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("application/{application_id}"),
    )
}

/// The ARN of a source server:
/// `arn:aws:mgn:<region>:<account>:source-server/<sourceServerID>`.
pub fn source_server_arn(region: &str, source_server_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("source-server/{source_server_id}"),
    )
}

/// The ARN of a network migration definition:
/// `arn:aws:mgn:<region>:<account>:network-migration-definition/<networkMigrationDefinitionID>`.
pub fn network_migration_definition_arn(region: &str, definition_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("network-migration-definition/{definition_id}"),
    )
}

/// Now, as the model's `ISO8601DatetimeString`: `YYYY-MM-DDTHH:MM:SS.fffffffffZ`.
///
/// 30 characters, inside the modelled length 19..32 and matching the modelled
/// pattern. The calendar rendering is `aws_smithy_types::DateTime`'s own RFC-3339
/// formatter (the SDK crate this service already depends on, so no date arithmetic is
/// written here); only the fraction is padded, to a fixed nine digits, so two of these
/// strings order the same way the instants they name do.
pub fn now_iso8601() -> String {
    iso8601(::aws_smithy_types::DateTime::from(
        ::std::time::SystemTime::now(),
    ))
}

/// A stored instant as the model's `ISO8601DatetimeString`, the way [`now_iso8601`]
/// renders the current one — so an instant a record stores renders the same string on
/// every read of it.
pub fn iso8601_at(at: ::std::time::SystemTime) -> String {
    iso8601(::aws_smithy_types::DateTime::from(at))
}

/// The instant an `ISO8601DatetimeString` names, or `None` when the string is not one.
///
/// A date FILTER is compared as the instant it names rather than as text: the strings
/// this service renders carry a nine-digit fraction and a client's need not carry one at
/// all, so two spellings of the same instant must select alike.
pub fn instant_from_iso8601(value: &str) -> Option<::std::time::SystemTime> {
    let parsed = ::aws_smithy_types::DateTime::from_str(
        value,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()?;
    ::std::time::SystemTime::try_from(parsed).ok()
}

fn iso8601(at: ::aws_smithy_types::DateTime) -> String {
    let rendered = at
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string());
    // `Format::DateTime` renders `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, omitting the
    // fraction when it is zero and trimming its trailing zeroes otherwise.
    let body = rendered.trim_end_matches('Z');
    let (seconds, fraction) = body.split_once('.').unwrap_or((body, ""));
    format!("{seconds}.{fraction:0<9}Z")
}

/// A fresh resource id: `prefix` followed by `body_len` `[0-9a-f]` characters — inside
/// the modelled `[0-9a-zA-Z]` alphabet — derived from the clock and a process-wide
/// counter, so two ids minted in the same instant still differ. Callers re-mint on the
/// vanishing chance the store already holds the result.
fn mint_id(prefix: &str, body_len: usize) -> String {
    use ::std::hash::{Hash, Hasher};

    static MINTED: ::std::sync::atomic::AtomicU64 = ::std::sync::atomic::AtomicU64::new(0);
    let sequence = MINTED.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);
    let nanos = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();

    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    (nanos, sequence).hash(&mut hasher);
    // 32 hex characters, so no `body_len` this service uses can index past the end.
    let mut body = format!("{:016x}{:016x}", hasher.finish(), sequence);
    // ASCII hex only, so the truncation is on a character boundary.
    body.truncate(body_len);
    format!("{prefix}{body}")
}

/// A fresh id in the model's uuid-shaped id form: [`mint_id`]'s hex body, grouped
/// 8-4-4-4-12 to match the pattern
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$` that every one of
/// them declares (`NetworkMigrationExecutionID`, `NetworkMigrationJobID`).
fn mint_uuid_shaped_id() -> String {
    let hex = mint_id("", 32);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The modelled refusal every gated operation answers for an account this service holds no
/// initialization of — a linked account an `accountID` member names, or one whose record
/// was taken back out — until an `InitializeService` has concluded for it.
///
/// The message names no request value: this refusal is about the account the request
/// is signed for, and the service answers one fixed sentence for it
/// (`Account not initialized`) rather than echoing the caller's `accountID` back. One
/// text for one condition, so a client matching the refusal sees the same message
/// whichever operation it called.
pub fn uninitialized_account() -> UninitializedAccountException {
    UninitializedAccountException {
        message: Some(UNINITIALIZED_ACCOUNT_MESSAGE.to_string()),
        code: None,
    }
}

/// The message [`uninitialized_account`] carries, as Application Migration Service
/// answers it for an account `InitializeService` has not completed for.
const UNINITIALIZED_ACCOUNT_MESSAGE: &str = "Account not initialized";

/// The modelled refusal for an `applicationID` the account holds no record of.
pub fn application_not_found(application_id: &str) -> ResourceNotFoundException {
    resource_not_found(APPLICATION_RESOURCE_TYPE, application_id)
}

/// The modelled `ResourceNotFoundException` for an id of `resource_type` that the
/// account holds no record of — the ONE place this service words a missing resource an
/// operation named by its TYPED ID (an `applicationID`, a
/// `networkMigrationDefinitionID`). An operation that names a resource of a KNOWN kind by
/// ARN refuses it through [`resource_not_found_by_arn`], which reports the id that ARN
/// carries; one that names a resource of ANY kind by ARN (the tag family's `resourceArn`)
/// knows no kind for a value that resolves to nothing, and words its refusal in
/// [`tagged_resource_not_found`].
///
/// `resourceType` names the resource KIND the way the API spells it, which is what a
/// client branching on the member compares against: the modelled resource shape's own
/// name for a kind the API words as one word (`Application`,
/// `NetworkMigrationDefinition`), and the kind written out in words for a kind the API
/// words that way (`Source server`, `Replication Configuration Template`). The ARN path
/// segment (`application/…`, `network-migration-definition/…`) is a different spelling of
/// the same kind and belongs in an ARN, not here.
///
/// ONE spelling per kind: the member and the sentence are built from the same value, so a
/// refusal cannot name the kind one way in the member a client matches on and another way in
/// the prose beside it.
fn resource_not_found(resource_type: &str, resource_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(resource_not_found_message(resource_type, resource_id)),
        code: None,
        resource_id: Some(resource_id.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

/// The SENTENCE this service words a missing resource of kind `resource_name` with: the
/// ONE wording of that condition, so an operation whose own model binds no 404 and refuses
/// such an id in the shape it does bind still words it the same way.
fn resource_not_found_message(resource_name: &str, resource_id: &str) -> String {
    format!("{resource_name} with Id: '{resource_id}' was not found")
}

/// [`resource_not_found`] for a resource the request addressed by ARN whose modelled ARN
/// pattern ENDS in the resource's own typed id (`…:connector/connector-…`,
/// `…:source-server/s-…`, `…:remote-source-action/rsa-…`).
///
/// Such an ARN says which resource was asked for twice over: the id is the part of it
/// that identifies the resource, and the partition, region and account around it only say
/// where it was looked for. So the refusal reports the ID that ARN carries
/// ([`arn_resource_id`], the one reading of an id out of an ARN this service has), in
/// `resourceId` and in the sentence built from it — the same value, and the same
/// sentence, a refusal of that id submitted on its own carries. A caller reading
/// `resourceId` to name what was missing therefore reads one id whichever member it
/// submitted it in. A value carrying no id segment at all is reported whole, since
/// nothing better is known about it.
fn resource_not_found_by_arn(resource_type: &str, arn: &str) -> ResourceNotFoundException {
    resource_not_found(resource_type, arn_resource_id(arn).unwrap_or(arn))
}

/// [`resource_not_found`] for a kind whose refusal also states the ACCOUNT the lookup was
/// served for: the same sentence, closed with ` in account <accountId>`.
///
/// A resource addressed through an `accountID` member lives in one account, and the
/// lookup that missed ran in exactly one, so the refusal says which — otherwise a caller
/// delegating across accounts cannot tell "no such id" from "not in the account you
/// asked about". The account is the one the request is served for
/// ([`account_key`]), never a value copied out of the store.
fn resource_not_found_in_account(
    resource_type: &str,
    resource_id: &str,
    account_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "{} in account {account_id}",
            resource_not_found_message(resource_type, resource_id)
        )),
        code: None,
        resource_id: Some(resource_id.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

/// The `resourceType` an application refusal names: the modelled resource shape
/// `com.amazonaws.mgn#ApplicationResource` without the `Resource` suffix, as the API
/// spells the kind.
const APPLICATION_RESOURCE_TYPE: &str = "Application";

/// The modelled refusal for a `name` another of the account's applications already
/// carries: within one account an application name identifies the application a caller
/// asked for, so a second one under the same name conflicts with it.
///
/// The sentence is the one Application Migration Service words this refusal with: fixed
/// text around the `name` the request asked for, with the application already holding
/// that name reported in `resourceId` beside it — the only two values the refusal
/// carries.
pub fn application_name_in_use(name: &str, application_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!("Application with name {name} already exists")),
        code: None,
        resource_id: Some(application_id.to_string()),
        resource_type: None,
        errors: None,
    }
}

/// The modelled refusal for an action on an archived application: the request conflicts
/// with the resource's current state. The message is the one sentence the service words
/// this refusal with, and it quotes no part of the request — the application the refusal
/// is about is named by the `resourceId` member beside it.
pub fn application_archived(application_id: &str) -> ConflictException {
    ConflictException {
        message: Some(ARCHIVED_APPLICATION_MESSAGE.to_string()),
        code: None,
        resource_id: Some(application_id.to_string()),
        resource_type: Some(APPLICATION_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The sentence [`application_archived`] carries, as Application Migration Service words
/// a request that asks an archived application to change.
const ARCHIVED_APPLICATION_MESSAGE: &str = "Cannot perform actions on an archived application";

/// The replication type `UpdateSourceServerReplicationType` may put a source server into:
/// the AGENTLESS one, which is what that operation documents itself as being for
/// ("SNAPSHOT_SHIPPING should be used for agentless replication",
/// `smithy_query(query="doc",shape="UpdateSourceServerReplicationType")`). It is one of the
/// model's `ReplicationType` values ([`crate::ops::types::REPLICATION_TYPE_VALUES`]).
///
/// Putting a server back under a replication AGENT is not something an API call does — the
/// agent is installed on the server itself — so the agent-based value is not a target this
/// API sets, and a request naming it is refused with
/// [`replication_type_not_valid_for_api`].
///
/// RECORDED behaviour, which is what this reading rests on: the operation's own prose says it
/// "Allows you to change between the AGENT_BASED replication type and the SNAPSHOT_SHIPPING
/// replication type", but the recorded wire refuses a request naming the agent-based type with
/// the modelled `ConflictException` and that API's own sentence — and refuses it BEFORE the
/// server the request names is looked up, i.e. on nothing but the type asked for. A rule keyed
/// on the stored server's current type instead could not reach that answer at all for an id the
/// account holds no server under, so the accepted target set is read from the request, and the
/// prose is read as describing the pair of types the member ranges over rather than the pair of
/// directions this API serves.
pub const AGENTLESS_REPLICATION_TYPE: &str = "SNAPSHOT_SHIPPING";

/// Whether `UpdateSourceServerReplicationType` may put a source server into
/// `replication_type` — the accepted target set of that API, which is
/// [`AGENTLESS_REPLICATION_TYPE`] alone.
///
/// A fact about the REQUEST, so the handler decides it from the request alone, ahead of
/// looking up the source server it names.
#[must_use]
pub fn api_may_set_replication_type(replication_type: &str) -> bool {
    replication_type == AGENTLESS_REPLICATION_TYPE
}

/// The modelled refusal for a request asking `api` to set a replication type that API may
/// not set ([`api_may_set_replication_type`]).
///
/// The sentence is the one Application Migration Service words this conflict with; its only
/// variable part is the API being called, which the caller named by calling it. The refusal
/// is about the request rather than about a resource, so it names no `resourceId` and no
/// `resourceType`: no source server has been looked up when it is answered.
pub fn replication_type_not_valid_for_api(api: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "API {api} not executed because server replication type is not valid for this API \
             - see API documentation for details"
        )),
        code: None,
        resource_id: None,
        resource_type: None,
        errors: None,
    }
}

/// The modelled refusal when the emulator's own [`ACCOUNT_QUOTA`] is reached: the
/// request cannot be served because this store tracks no further accounts.
pub fn account_quota_exceeded() -> ValidationException {
    ValidationException {
        message: Some(format!(
            "This emulator tracks at most {ACCOUNT_QUOTA} initialized accounts."
        )),
        code: None,
        // The request carries no member at all, so no field is at fault: the classified
        // reason is [`VALIDATION_OTHER`], as it is for every refusal of this service that
        // is not about a value the caller submitted.
        reason: Some(VALIDATION_OTHER.to_string()),
        field_list: None,
    }
}

/// The modelled refusal for an account already holding [`APPLICATION_QUOTA`]
/// applications.
pub fn application_quota_exceeded(account_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of {APPLICATION_QUOTA} applications."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(APPLICATION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(APPLICATION_QUOTA).ok(),
    }
}

/// The modelled refusal for a `networkMigrationDefinitionID` the account holds no
/// record of.
pub fn network_migration_definition_not_found(definition_id: &str) -> ResourceNotFoundException {
    resource_not_found(NETWORK_MIGRATION_DEFINITION_RESOURCE_TYPE, definition_id)
}

/// The modelled refusal for a `networkMigrationExecutionID` the named definition of the
/// account holds no record of.
pub fn network_migration_execution_not_found(execution_id: &str) -> ResourceNotFoundException {
    resource_not_found(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE, execution_id)
}

/// The `resourceType` a network-migration-execution refusal names: the modelled shape
/// `com.amazonaws.mgn#NetworkMigrationExecution`, as the API spells the kind (the model
/// binds no `NetworkMigrationExecutionResource`, so the structure's own name is how the
/// API names it).
pub(crate) const NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE: &str = "NetworkMigrationExecution";

/// The modelled refusal for a `resourceArn` naming no resource the account holds — the
/// ONE wording the tag operations state a missing resource with.
///
/// The request named an ARN and no typed id, and an ARN that resolves to nothing names
/// no resource KIND either, so the sentence names neither: the service answers one
/// fixed text for the condition ([`TAGGED_RESOURCE_NOT_FOUND_MESSAGE`]) and reports the
/// value the caller submitted in `resourceId`, which is the only thing known about what
/// was missing.
pub fn tagged_resource_not_found(resource_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(TAGGED_RESOURCE_NOT_FOUND_MESSAGE.to_string()),
        code: None,
        resource_id: Some(resource_arn.to_string()),
        resource_type: None,
    }
}

/// The message [`tagged_resource_not_found`] carries, as Application Migration Service
/// words a not-found refusal of a resource addressed by ARN.
const TAGGED_RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// The most tags one resource carries, as `TagResource` documents it ("Each resource
/// can have a maximum of 50 tags") and the model's `TagsMap` bounds it (`@length`
/// 0..50). One request's map is held to that bound at the boundary; the MERGED set a
/// write would leave on the resource is held to it by the handler.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The modelled refusal for a tag write that would leave `resulting` tags on one
/// resource, past [`MAX_TAGS_PER_RESOURCE`].
///
/// A field validation, named after the member the pairs arrived in, the way this
/// service's other field refusals are.
pub fn resource_tag_limit_exceeded(resulting: usize) -> ValidationException {
    let message = format!(
        "A resource can have a maximum of {MAX_TAGS_PER_RESOURCE} tags, and these tags \
         would give it {resulting}."
    );
    ValidationException {
        message: Some(message.clone()),
        code: None,
        reason: Some(VALIDATION_FIELD_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: Some("tags".to_string()),
            message: Some(message),
        }]),
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_DEFINITION_QUOTA`] network migration definitions.
pub fn network_migration_definition_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_DEFINITION_QUOTA} network migration definitions."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_DEFINITION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_DEFINITION_QUOTA).ok(),
    }
}

/// The `resourceType` a network-migration-definition refusal names: the modelled
/// resource shape `com.amazonaws.mgn#NetworkMigrationDefinitionResource` without the
/// `Resource` suffix, as the API spells the kind.
const NETWORK_MIGRATION_DEFINITION_RESOURCE_TYPE: &str = "NetworkMigrationDefinition";

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_EXECUTION_QUOTA`] network migration executions, so no further
/// definition can be staged one.
pub fn network_migration_execution_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_EXECUTION_QUOTA} network migration executions."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_DEFINITION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_EXECUTION_QUOTA).ok(),
    }
}

/// The modelled refusal for `cidrMappings` on a definition that is not migrating into
/// VPCs that already exist.
///
/// The model documents the constraint on the member itself — "CIDR mappings can be
/// provided only when `vpcProvisioningStrategy` is set to `USE_EXISTING`" — and cannot
/// express it, so it is refused here: a field validation, named after the field it is
/// about.
pub fn cidr_mappings_need_existing_vpcs() -> ValidationException {
    ValidationException {
        message: Some(format!(
            "cidrMappings can be provided only when vpcProvisioningStrategy is \
             {VPC_PROVISIONING_USE_EXISTING}."
        )),
        code: None,
        reason: Some(VALIDATION_FIELD_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: Some("cidrMappings".to_string()),
            message: Some(format!(
                "cidrMappings is allowed only with vpcProvisioningStrategy \
                 {VPC_PROVISIONING_USE_EXISTING}."
            )),
        }]),
    }
}

/// The sentence Application Migration Service words a refusal of a `nextToken` it cannot
/// resume from with: WHOLLY fixed text, carrying no part of the request.
///
/// A refusal's message is part of its contract, so it is the service's sentence rather than
/// a description of the offending value: the token is not echoed back, which is also what
/// makes the message the same for every such refusal, so a client, a harness or a
/// log-based alarm matching on it matches them all.
pub const VALIDATION_FAILED: &str = "Validation failed";

/// The member such a refusal is about, as every paginated operation of this service names
/// it: the `nextToken` the request carried.
const PAGINATION_TOKEN_MEMBER: &str = "nextToken";

/// What the `fieldList` entry of such a refusal says about that member: why the value is
/// not acceptable, in fixed text that quotes nothing the request carried.
const PAGINATION_TOKEN_FIELD_MESSAGE: &str = "not a pagination token this service issued";

/// The modelled refusal for a `nextToken` this service cannot resume from — a string it
/// never issued, or one whose anchor record the current selection no longer holds.
///
/// The ONE wording of that refusal, so every paginated operation of this service answers
/// one sentence ([`VALIDATION_FAILED`]) for it; the operations whose own model declares no
/// client-input error carry the same sentence through `crate::scaffolded`, which renders
/// the same 400 `ValidationException`.
pub fn unresumable_pagination_token() -> ValidationException {
    ValidationException {
        message: Some(VALIDATION_FAILED.to_string()),
        code: None,
        reason: Some(VALIDATION_FIELD_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: Some(PAGINATION_TOKEN_MEMBER.to_string()),
            message: Some(PAGINATION_TOKEN_FIELD_MESSAGE.to_string()),
        }]),
    }
}

/// The `ValidationExceptionReason` for a request a member of which is not acceptable.
///
/// Application Migration Service carries this member as the model enum entry's NAME
/// rather than as the value it declares: every recorded refusal of this API shows the
/// SCREAMING_SNAKE_CASE form in the body (a refused field validation reports
/// `FIELD_VALIDATION_FAILED`, a refused initialization reports `OTHER`), so that is what
/// a client branching on `reason` reads. The declared value the name belongs to is
/// asserted at compile time below, so the pair cannot drift from the model.
pub const VALIDATION_FIELD_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The `ValidationExceptionReason` for a request this service cannot serve for a reason
/// that is NOT about a member of it: the operation is known, the body parsed, and no
/// field is at fault, so the remaining value the model declares is the one that classifies
/// it. Carried in the same form as [`VALIDATION_FIELD_FAILED`], and the ONE definition of
/// this value for the service.
pub const VALIDATION_OTHER: &str = "OTHER";

/// The model still declares the two reasons the constants above are the wire form of: the
/// build fails on a model that stops declaring either, rather than leaving this service
/// answering a reason the model no longer carries.
const _: (&str, &str) = (
    validation_exception_reason("fieldValidationFailed"),
    validation_exception_reason("other"),
);

/// The `ValidationExceptionReason` value the model spells `wanted`, resolved at compile
/// time against `ops::types::VALIDATION_EXCEPTION_REASON_VALUES` (generated from the
/// Smithy model). A name the model does not declare is a compile error, not a wire value
/// no client would recognise.
const fn validation_exception_reason(wanted: &str) -> &str {
    let declared = crate::ops::types::VALIDATION_EXCEPTION_REASON_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such ValidationExceptionReason")
}

/// Whether two strings are the same bytes — `==` is not available in a `const fn`.
const fn same_ascii(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// The modelled server fault for an engine this service has no store in — the only
/// way [`service_state`] answers `None`. Never answered with a fresh engine: that
/// would hand the request a private store dropped when it returns.
pub fn state_unavailable() -> InternalServerException {
    InternalServerException {
        message: "the Application Migration Service store is unavailable".to_string(),
        retry_after_seconds: 0,
    }
}

/// The audit record a state-changing operation owes: which operation ran, on whose
/// account and resource, for which presented access key id, and how it ended.
///
/// Records only identifiers: the presented AKID names the caller the way CloudTrail
/// does, and no credential, header or payload member is logged.
pub fn audit(
    parts: &http::request::Parts,
    operation: &str,
    account_id: &str,
    resource: &str,
    outcome: &str,
) {
    ::tracing::info!(
        target: "emulator::audit",
        service = ARN_NAMESPACE,
        operation,
        account_id,
        resource,
        outcome,
        akid = %::emulator_server::extract_akid(&parts.headers),
        "state-changing operation"
    );
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsMgnApplicationmigrationserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsMgnApplicationmigrationserviceState>)
}

#[cfg(test)]
mod account_gate_tests {
    use super::*;

    /// The LINKED-account forms the gate is asked about: the accounts an operation's
    /// `accountID` member addresses, in spellings the modelled member allows (`@length` 12,
    /// `[0-9]{12,}`), none of them the one this emulator's own credentials speak for.
    fn linked_account_forms() -> Vec<(&'static str, String)> {
        vec![
            ("another account", "123456789012".to_string()),
            ("digits ending in zero", "999999999990".to_string()),
            ("a single digit apart from the served one", {
                let served = ::engine::emulator_account_id();
                format!("{}1", &served[..served.len() - 1])
            }),
        ]
    }

    /// RULE: the gate holds the account this emulator serves from the moment a store comes
    /// up, and otherwise exactly the accounts an initialization was recorded for: so a store
    /// that has just come up answers the gate `true` for the served account and `false` for
    /// every linked account, recording one opens the gate for that account and for no other,
    /// and taking a record back out closes it again.
    #[test]
    fn the_gate_holds_the_served_account_and_the_accounts_an_initialization_recorded() {
        let served = ::engine::emulator_account_id().to_string();
        let fresh = ComAmazonawsMgnApplicationmigrationserviceState::default();
        assert_eq!(
            fresh.initialized_accounts.len(),
            1,
            "a store that has just come up holds exactly the served account's initialization, \
             got {} account(s)",
            fresh.initialized_accounts.len()
        );
        assert!(
            fresh.is_initialized(&served),
            "case \"the account this emulator serves\": the served account must answer the gate \
             true on a store that has just come up, got false"
        );
        for (case, account) in linked_account_forms() {
            assert!(
                !fresh.is_initialized(&account),
                "case {case:?}: an account nothing has initialized must answer the gate false, \
                 got true"
            );
        }

        for (recorded_case, recorded) in linked_account_forms()
            .into_iter()
            .chain([("the account this emulator serves", served.clone())])
        {
            let mut store = ComAmazonawsMgnApplicationmigrationserviceState::default();
            assert!(
                store.initialize_account(&recorded),
                "case {recorded_case:?}: recording the initialization must be accepted"
            );
            for (case, account) in linked_account_forms()
                .into_iter()
                .chain([("the account this emulator serves", served.clone())])
            {
                // The account the initialization was recorded for and the served account,
                // which comes up initialized: no other account rides along with a record.
                let expected = account == recorded || account == served;
                assert_eq!(
                    store.is_initialized(&account),
                    expected,
                    "case {case:?} (initialized {recorded_case:?}): expected the gate to answer \
                     {expected}, got {}",
                    store.is_initialized(&account)
                );
            }
            // The record is a set membership, so recording it again changes nothing, and
            // taking it back out leaves the account where an account nothing holds a record
            // of stands.
            let recorded_count = store.initialized_accounts.len();
            assert!(
                store.initialize_account(&recorded),
                "case {recorded_case:?}: a repeated initialization must still be accepted"
            );
            assert_eq!(
                store.initialized_accounts.len(),
                recorded_count,
                "case {recorded_case:?}: a repeated initialization must record no second account"
            );
            assert!(
                store.initialized_accounts.remove(&recorded),
                "case {recorded_case:?}: the recorded account must be removable"
            );
            assert!(
                !store.is_initialized(&recorded),
                "case {recorded_case:?}: an account whose record was taken out must be refused \
                 again"
            );
        }
    }

    /// RULE: `UpdateSourceServerReplicationType` may set the AGENTLESS replication type and
    /// no other value of the modelled `ReplicationType` enumeration, and the refusal for a
    /// value outside that set names the API the caller called.
    #[test]
    fn only_the_agentless_replication_type_is_a_target_this_api_sets() {
        assert!(
            crate::ops::types::REPLICATION_TYPE_VALUES.contains(&AGENTLESS_REPLICATION_TYPE),
            "the accepted target must be one of the modelled values {:?}, got {}",
            crate::ops::types::REPLICATION_TYPE_VALUES,
            AGENTLESS_REPLICATION_TYPE
        );
        for value in crate::ops::types::REPLICATION_TYPE_VALUES {
            let expected = *value == AGENTLESS_REPLICATION_TYPE;
            assert_eq!(
                api_may_set_replication_type(value),
                expected,
                "case {value:?}: expected the API to accept it {expected}, got {}",
                api_may_set_replication_type(value)
            );
        }
        let refusal = replication_type_not_valid_for_api("UpdateSourceServerReplicationType");
        assert_eq!(
            refusal.message.as_deref(),
            Some(
                "API UpdateSourceServerReplicationType not executed because server replication \
                 type is not valid for this API - see API documentation for details"
            ),
            "the refusal names the API being called, got {:?}",
            refusal.message
        );
    }

    /// RULE: the account keyspace is bounded ([`ACCOUNT_QUOTA`]) — an account already
    /// recorded can always be recorded again, and a store at the bound records no new one.
    #[test]
    fn the_account_keyspace_is_bounded() {
        let mut store = ComAmazonawsMgnApplicationmigrationserviceState::default();
        // The store comes up holding the served account's initialization alone, so the bound
        // is reached by the initializations that fill the rest of the keyspace.
        for index in 0..ACCOUNT_QUOTA - store.initialized_accounts.len() {
            let account = format!("{:012}", index + 1);
            assert!(
                store.initialize_account(&account),
                "case {account:?}: an account within the bound must be recordable, at {index}"
            );
        }
        let held = format!("{:012}", 1);
        assert!(
            store.can_initialize(&held),
            "case \"an account already recorded\": a store at the bound must still accept it, \
             got false"
        );
        let beyond = format!("{:012}", ACCOUNT_QUOTA + 1);
        assert!(
            !store.initialize_account(&beyond),
            "case {beyond:?}: a store at the bound must record no further account, got true"
        );
        assert_eq!(
            store.initialized_accounts.len(),
            ACCOUNT_QUOTA,
            "the bound must hold however many onboardings were attempted"
        );
    }
}
