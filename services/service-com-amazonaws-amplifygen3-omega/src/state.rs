// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-amplifygen3-omega service.
//!
//! The app is this service's root resource: an app is addressed by its own name, and
//! every environment is addressed by the app that holds it plus its own name
//! (`smithy_query query="operation" operation="GetEnvironment"`), so the store is a map
//! of apps, each holding its own map of environments. Both are `BTreeMap`s, which gives
//! every listing one total order over names and lets a continuation token resume at the
//! name after the last one reported.
//!
//! What a read reports is DERIVED here rather than in each handler, so two operations
//! cannot report one stored app differently.
//!
//! The CloudWatch Logs log group an environment's access-log delivery writes to — the
//! one the environment's `Web.AccessLogConfig` names — is provisioned by
//! [`access_log_delivery`], which is also where the settings it is created with live.
//!
//! The Git provider accounts this account is connected to are a second root, beside the
//! apps: they are addressed by the provider and the owner rather than by an app, and the
//! operations that read a connected repository answer from [`git_connections`]. The
//! network connectors are a third, addressed by their own names, and live in
//! [`network_connectors`].

pub mod access_control;
pub mod access_log_delivery;
pub mod branches;
pub mod environment_updates;
pub mod git_connections;
pub mod identity_provider;
pub mod network_connectors;
pub mod plan_violations;
pub mod source_uploads;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use ::service_common::page_tokens::{page_cursor, page_token, scope_digest, PageTokenKey};

pub use access_control::{
    reported_provider_type, AccessControl, AccessControlTransition, ACCESS_CONTROL_SETTLE_SPAN,
    ACCESS_CONTROL_STATUS_DISABLED, ACCESS_CONTROL_STATUS_DISABLING, ACCESS_CONTROL_STATUS_ENABLED,
    ACCESS_CONTROL_STATUS_ENABLING, ACCESS_CONTROL_STATUS_UPDATING,
    PROVIDER_TYPE_IAM_IDENTITY_CENTER, PROVIDER_TYPE_OIDC,
};
pub use access_log_delivery::{
    access_log_group_name, database_log_group_name, delivers_access_logs_to_cloud_watch_logs,
    provisioned_access_log_config, provisioned_log_group_arn, waf_log_group_name,
    ACCESS_LOG_DELIVERY_DISABLED, ACCESS_LOG_RETENTION_IN_DAYS,
    CLOUD_WATCH_LOGS_DELIVERY_ENABLED, DEFAULT_ACCESS_LOG_SAMPLING_RATE,
    DISABLED_ACCESS_LOG_SAMPLING_RATE,
};
pub use source_uploads::{
    digest_mismatch_message, digest_names_bytes, mint_source_upload_id, mint_upload_token,
    parse_source_upload_zip_path, source_upload_not_found_message, source_upload_zip_path,
    source_upload_zip_url, too_many_source_uploads_message, SourceUpload, SourceUploadTarget,
    SourceUploads, MAX_SOURCE_UPLOADS, MAX_STORED_ZIP_BYTES, MAX_ZIP_BYTES,
    SOURCE_UPLOAD_URL_VALIDITY, SOURCE_UPLOAD_WINDOW, UPLOAD_URL_UNAVAILABLE_MESSAGE,
};
pub use branches::{
    branch_arn, parse_branch_arn, Branch, BranchArnParts, RestoreWindow, BRANCH_DOES_NOT_EXIST,
    BRANCH_NOT_RESTORABLE,
};
pub use git_connections::{
    branch_not_found_message, file_not_found_message, file_too_large_message,
    git_blob_object_id, git_connection_disconnected_message, git_connection_key,
    git_provider_display_name, repository_clone_url, repository_name, repository_not_found_message,
    repository_order_key, GitBranch, GitConnection, GitRepository, DEFAULT_BRANCH_NAME,
    MAX_FILE_BYTES,
};
pub use identity_provider::{
    announced_endpoint_base, discovered_oidc_endpoints, identity_provider_not_found_message,
    issuer_not_discoverable_message, stored_oidc_config, IdentityProvider, OidcEndpoints,
    StoredIdentityProviderConfig, StoredOidcConfig, DEFAULT_ACCESS_CONTROL_GRANT_TYPE,
    DEFAULT_ACCESS_CONTROL_TOKEN_TYPE, DEFAULT_REFRESH_TOKEN_STRATEGY,
    IDENTITY_PROVIDER_STATUS_ACTIVE,
};
pub use network_connectors::{
    network_connector_arn, network_connector_deleting_message, network_connector_exists_message,
    network_connector_not_found_message, too_many_network_connectors_message, NetworkConnector,
    NetworkConnectorTransition, MAX_NETWORK_CONNECTORS, NETWORK_CONNECTOR_SETTLE_SPAN,
    NETWORK_CONNECTOR_STATUS_ACTIVE, NETWORK_CONNECTOR_STATUS_CREATING,
    NETWORK_CONNECTOR_STATUS_DELETING, NETWORK_CONNECTOR_STATUS_UPDATING,
};
pub use environment_updates::{
    enables_access_log_delivery, enables_database_log_delivery, enables_waf_log_delivery,
    merge_environment_backend, merge_environment_network, merge_environment_web,
    only_turns_off_backend_logs, updated_environment_source, updated_waf_log_configs,
};
pub use plan_violations::{
    plan_limits, plan_limits_unavailable_message, violation_code_rank, PlanLimits,
    MAX_PLAN_VIOLATIONS, PLAN_TIER_BASIC, PLAN_TIER_PRO, VIOLATION_CODES,
};

use crate::ops::types::{
    AccessLogConfig, AppBackend, AppBackendRequest, AppBuildConfig, AppBuildConfigRequest,
    AppGitHubSource,
    AppGitLabSource, AppSourceConfig, AppSourceConfigRequest, AppUpdateBuildConfigRequest,
    AppUpdateSourceConfigRequest,
    AppWebConfig, AppWebConfigRequest,
    DatabaseConfig, DatabaseConfigRequest, EnvironmentBackend, EnvironmentBackendConfigRequest,
    EnvironmentAliasConfig, EnvironmentGitSource, EnvironmentNetworkConfig,
    EnvironmentNetworkConfigRequest, EnvironmentSourceConfig, EnvironmentWebConfig,
    EnvironmentWebConfigRequest, GetEnvironmentOutput, GradualRolloutConfig, PresetConfig,
    SkewProtectionConfig, WafConfig, WafLogConfig,
};

/// The ARN namespace and SigV4 signing name of this service (`OPERATIONS.md`, the
/// `aws.api#service` trait), and so the service segment of every ARN it mints.
pub const ARN_SERVICE: &str = "amplifygen3";

/// The region a minted ARN falls back to when the request carries no usable SigV4
/// credential scope — an unsigned, in-process call, say.
pub const DEFAULT_REGION: &str = "us-east-1";

/// `AppEnvironmentType`'s value for the environment an app's production traffic is
/// served from (`smithy_query shape=AppEnvironmentType`).
pub const APP_ENVIRONMENT_TYPE_PRODUCTION: &str = "PRODUCTION";

/// `AppEnvironmentType`'s value for the environment an app's pull requests are previewed
/// in.
pub const APP_ENVIRONMENT_TYPE_PREVIEW: &str = "PREVIEW";

/// Both values of `AppEnvironmentType`, which `DefaultEnvironmentsConfiguration` carries
/// one entry for each of: "The settings for the Production and Preview environments that
/// Amplify creates for the app. Specify one entry for each environment."
pub const APP_ENVIRONMENT_TYPES: &[&str] =
    &[APP_ENVIRONMENT_TYPE_PRODUCTION, APP_ENVIRONMENT_TYPE_PREVIEW];

/// `EnvironmentType`'s value for an environment a caller created with
/// `CreateEnvironment` (`smithy_query shape=EnvironmentType`).
pub const ENVIRONMENT_TYPE_CUSTOM: &str = "CUSTOM";

/// `BackendStatus`'s value while an app's backend is still being created
/// (`smithy_query shape=BackendStatus`).
pub const BACKEND_STATUS_CREATING: &str = "CREATING";

/// `BackendStatus`'s value once the app's backend can be deployed to.
pub const BACKEND_STATUS_READY: &str = "READY";

/// `EnvironmentRolePermissionMode`'s value an environment's role takes when the request
/// names none: "The permission mode for the environment's IAM role. The default is
/// SCOPED." (`smithy_query shape=EnvironmentPermissionsConfigRequest`,
/// member `PermissionMode`).
pub const DEFAULT_PERMISSION_MODE: &str = "SCOPED";

/// `EnvironmentRolePermissionMode`'s value for a role the environment uses in full
/// (`smithy_query shape=EnvironmentRolePermissionMode`, whose values are `SCOPED` and
/// `FULL`), the mode an update may state only together with the role it applies to.
pub const FULL_PERMISSION_MODE: &str = "FULL";

/// The migrations directory an app's backend takes when the request names none or names
/// the empty string: "The directory that contains the migration files, relative to the
/// root of the source. The default is migrations. Specify an empty string to reset to
/// the default." (`smithy_query shape=AppBackendRequest`, member
/// `MigrationsDirectory`).
pub const DEFAULT_MIGRATIONS_DIRECTORY: &str = "migrations";

/// The install command an app's build settings take when the request names none.
///
/// `AppBuildConfigRequest` leaves every command optional while `AppBuildConfig` makes
/// `InstallCommand`, `BuildCommand` and `OutputDirectory` `@required`, so an app always
/// HAS build settings and a request that names none is asking for the defaults. Amplify
/// derives them from the source repository, which this emulator does not fetch, so the
/// stored default is the npm command for the step.
pub const DEFAULT_INSTALL_COMMAND: &str = "npm ci";

/// The build command an app's build settings take when the request names none; see
/// [`DEFAULT_INSTALL_COMMAND`].
pub const DEFAULT_BUILD_COMMAND: &str = "npm run build";

/// The output directory an app's build settings take when the request names none: the
/// deploy-specification directory Amplify Hosting reads a build's output from; see
/// [`DEFAULT_INSTALL_COMMAND`].
pub const DEFAULT_OUTPUT_DIRECTORY: &str = ".amplify-hosting";

/// `RolloutPreset`'s value for a rollout that sends every request to the new
/// deployment at once — no gradual rollout at all
/// (`smithy_query shape=RolloutPreset`), and so the schedule an environment is created
/// with when its create request names none: a deployment to a new environment goes live
/// as a whole.
pub const DEFAULT_ROLLOUT_PRESET: &str = "ALL_AT_ONCE";

/// `EnvironmentAliasRoutingMode`'s value for an alias that follows the environment's
/// newest deployment by itself (`smithy_query shape=EnvironmentAliasRoutingMode`, whose
/// other value is `MANUAL`), and so the routing an environment is created with: nothing
/// has pinned its alias to a deployment of the caller's choosing yet.
pub const DEFAULT_ALIAS_ROUTING_MODE: &str = "AUTO_ROUTE_TO_LATEST";

/// `SkewProtectionStatus`'s value for version skew protection that is on
/// (`smithy_query shape=SkewProtectionStatus`), which is how an environment is created:
/// a client that loaded one deployment's assets keeps reaching that deployment while
/// its cookie lasts.
pub const SKEW_PROTECTION_ENABLED: &str = "ENABLED";

/// How long the version skew protection cookie of an environment this service creates
/// lasts: one day, well inside `CookieMaxAgeSeconds`' own `@range(min: 0, max: 604800)`
/// (`smithy_query shape=CookieMaxAgeSeconds`).
///
/// Recorded behavior: no member of a create request states a cookie age — neither
/// `DefaultEnvironmentConfiguration` nor `CreateEnvironment`'s `Web` lets a caller name
/// the status either (`smithy_query shape=EnvironmentWebConfigRequest`) — so an
/// environment is created with the age Amplify gives it, and `UpdateEnvironment` is what
/// states another.
pub const DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS: i32 = 86_400;

/// The branch pattern the PREVIEW environment an app is created with tracks: every
/// branch, because a preview environment deploys pull requests from any branch rather
/// than one named branch. The PRODUCTION environment takes the request's
/// `ProductionBranch` instead (`smithy_query shape=AppGitHubSourceRequest`, member
/// `ProductionBranch`: "CreateApp uses this only to set the branch patterns of the
/// Production and Preview environments that it creates").
pub const PREVIEW_BRANCH_MATCH_PATTERN: &str = "*";

/// `DeploymentTriggerEvent`'s value for a push to a tracked branch — what deploys the
/// PRODUCTION environment an app is created with
/// (`smithy_query shape=DeploymentTriggerEvent`).
pub const DEPLOYMENT_TRIGGER_EVENT_PUSH: &str = "PUSH";

/// `DeploymentTriggerEvent`'s value for a pull request — what deploys the PREVIEW
/// environment an app is created with.
pub const DEPLOYMENT_TRIGGER_EVENT_PULL_REQUEST: &str = "PULL_REQUEST";

/// The largest page any listing of this service answers: the maximum of `MaxResults`'
/// own `@range(min: 1, max: 50)` (`smithy_query query="operation" operation="ListApps"`),
/// and so also the page size a request that names no `MaxResults` gets.
pub const MAX_PAGE_SIZE: i32 = 50;

/// How long after `CreateApp` the app's backend reports [`BACKEND_STATUS_READY`]
/// instead of [`BACKEND_STATUS_CREATING`].
///
/// A CHOSEN span, not an AWS-documented one: the model only states that "the backend is
/// created asynchronously, so wait until the status is READY before you deploy"
/// (`smithy_query shape=AppBackend`, member `Status`). It is long enough that a caller
/// reading the app straight after creating it still sees `CREATING`, and short enough
/// that a caller polling for `READY` is not kept waiting. Nothing sleeps on it: the
/// instant it comes due is stored and compared against the clock at each read.
pub const BACKEND_SETTLE_DELAY: Duration = Duration::from_secs(3);

/// The most apps this emulator stores.
///
/// A MEMORY BOUND, not an AWS quota: `CreateApp` is reachable by any caller and stores a
/// caller-sized record (source settings, build commands, tags, two environments) per
/// call, so without a ceiling a request loop grows the process until the host is out of
/// memory. Past it `CreateApp` answers its own modelled `ServiceQuotaExceededException`
/// (HTTP 402) — the channel this service declares for a create a limit stops.
pub const MAX_APPS: usize = 200;

/// The most environments this emulator stores for ONE app, for the same reason as
/// [`MAX_APPS`]. `CreateEnvironment` answers `ServiceQuotaExceededException` past it.
pub const MAX_ENVIRONMENTS_PER_APP: usize = 50;

/// Per-service state for com-amazonaws-amplifygen3-omega. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAmplifygen3OmegaState {
    /// Every app this service holds, keyed by the name it is addressed by. A
    /// `BTreeMap`, so `ListApps` walks one total order and a continuation token can
    /// name the position it stopped at.
    pub apps: BTreeMap<String, App>,
    /// Every source upload this service holds, keyed by the id it is addressed by — the
    /// .zip artifacts an app's source is deployed from, with the destination each
    /// publishes ([`source_uploads`]). A `BTreeMap` for the same reason as [`Self::apps`].
    pub source_uploads: SourceUploads,
    /// Every Git provider account this account is connected to, keyed by the provider and
    /// the owner each connection is for ([`git_connection_key`]). A `BTreeMap` for the same
    /// reason as [`Self::apps`]: one total order for a listing to walk.
    ///
    /// Empty until a connection is made, which is what makes a read of a repository answer
    /// the modelled `GitConnectionDisconnectedException`.
    pub git_connections: BTreeMap<(String, String), GitConnection>,
    /// Every network connector this account holds, keyed by the name it is addressed by
    /// — the VPC access an app's environments reach their own resources through
    /// ([`network_connectors`]). A third root beside the apps and the Git connections,
    /// because a connector is addressed by its own name rather than through an app, and a
    /// `BTreeMap` for the same reason as [`Self::apps`].
    pub network_connectors: BTreeMap<String, NetworkConnector>,
    /// The secret this store's continuation tokens are authenticated under, drawn from
    /// the system's randomness when the store is created.
    page_tokens: PageTokenKey,
}

impl ComAmazonawsAmplifygen3OmegaState {
    /// The app `app_name` addresses, or `None` when this store holds none.
    pub fn app(&self, app_name: &str) -> Option<&App> {
        self.apps.get(app_name)
    }

    /// The app `app_name` addresses, for a caller about to write to it.
    pub fn app_mut(&mut self, app_name: &str) -> Option<&mut App> {
        self.apps.get_mut(app_name)
    }

    /// The connection to `owner`'s account at `provider`, or `None` when this account has
    /// no connection to it.
    pub fn git_connection(&self, provider: &str, owner: &str) -> Option<&GitConnection> {
        self.git_connections
            .get(&git_connection_key(provider, owner))
    }

    /// The connection to `owner`'s account at `provider`, for a caller about to write to
    /// it.
    pub fn git_connection_mut(&mut self, provider: &str, owner: &str) -> Option<&mut GitConnection> {
        self.git_connections
            .get_mut(&git_connection_key(provider, owner))
    }

    /// The key this store's page tokens are minted and read under. `Copy`, so a read
    /// takes it before borrowing the records it is about to report.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_tokens
    }

    /// The network connector `network_connector_name` addresses, or `None` when this
    /// account holds none under that name.
    ///
    /// A connector whose delete has settled is one this account no longer holds
    /// ([`NetworkConnector::exists`]), so a caller passes the instant it is reading at and
    /// gets nothing back for it, whether or not the record it left behind has been
    /// reclaimed yet.
    pub fn network_connector(
        &self,
        network_connector_name: &str,
        now: SystemTime,
    ) -> Option<&NetworkConnector> {
        self.network_connectors
            .get(network_connector_name)
            .filter(|connector| connector.exists(now))
    }

    /// The network connector `network_connector_name` addresses, for a caller about to
    /// write to it, or `None` when this account holds none under that name at `now`.
    pub fn network_connector_mut(
        &mut self,
        network_connector_name: &str,
        now: SystemTime,
    ) -> Option<&mut NetworkConnector> {
        self.network_connectors
            .get_mut(network_connector_name)
            .filter(|connector| connector.exists(now))
    }

    /// Drop every network connector whose delete the clock has already settled: the
    /// deletion was owed at that instant whether or not anybody called, and the record is
    /// only kept until then so a read inside the span still reports `DELETING`.
    ///
    /// Called by the WRITES that walk the connectors, which is what keeps
    /// [`MAX_NETWORK_CONNECTORS`] a bound on what is stored rather than on what is held;
    /// a read needs no such pass, because it addresses a connector only while
    /// [`NetworkConnector::exists`] holds.
    pub fn reclaim_deleted_network_connectors(&mut self, now: SystemTime) {
        self.network_connectors
            .retain(|_, connector| connector.exists(now));
    }

    /// The tags carried by the resource `resource_arn` addresses, or `None` when this
    /// store holds no resource under that ARN.
    ///
    /// The tagging surface addresses a resource by the ARN it was MINTED with
    /// (`ListTagsForResource`, `TagResource` and `UntagResource` all bind
    /// `resourceArn`), so the lookup matches the ARN each stored resource reports —
    /// [`App::app_arn`], [`Environment::environment_arn`] and
    /// [`NetworkConnector::network_connector_arn`], the resource classes this service
    /// stores tags on — rather than taking a name apart from the ARN's text. An ARN of another service, another region or another account therefore
    /// resolves to nothing, exactly as one naming a resource that was never created or
    /// has been deleted does.
    pub fn resource_tags(
        &self,
        resource_arn: &str,
        now: SystemTime,
    ) -> Option<&BTreeMap<String, String>> {
        if let Some(connector) = self
            .network_connectors
            .values()
            .find(|connector| connector.network_connector_arn == resource_arn)
            .filter(|connector| connector.exists(now))
        {
            return Some(&connector.tags);
        }
        self.apps.values().find_map(|app| {
            if app.app_arn == resource_arn {
                return Some(&app.tags);
            }
            app.environments
                .values()
                .find(|environment| environment.environment_arn == resource_arn)
                .map(|environment| &environment.tags)
        })
    }
}

/// One app, as the operations that read it report it.
#[derive(Debug, Clone)]
pub struct App {
    /// The name this app is addressed by, and the key it is stored under.
    pub app_name: String,
    /// The ARN minted for it when it was created, from [`app_arn`].
    pub app_arn: String,
    /// The source repository the app deploys from, absent for an app created without
    /// one.
    pub source_config: Option<AppSourceConfig>,
    /// The app's web hosting settings, with the defaults of
    /// [`DEFAULT_INSTALL_COMMAND`] and its siblings already applied — absent for an app
    /// no web configuration has ever been set on, which has no build settings to
    /// report.
    pub web: Option<AppWebConfig>,
    /// The app's backend, absent for a frontend-only app ("Omit this for a
    /// frontend-only app", `smithy_query query="operation" operation="CreateApp"`,
    /// member `Backend`).
    pub backend: Option<Backend>,
    /// The web ACL associations this app has. Empty until one is made, which is what
    /// makes `GetApp` omit `WafConfigs` ("Omitted when the app has no web ACL
    /// association").
    pub waf_configs: Vec<WafConfig>,
    /// The tags the app carries.
    pub tags: BTreeMap<String, String>,
    /// When the app was created.
    pub created_at: SystemTime,
    /// When the app last changed: the instant it was created until a write changes it,
    /// and the instant of that write from then on. Every writer sets it, so a read
    /// always reports when the app it reports was last touched.
    pub updated_at: SystemTime,
    /// The app's environments, keyed by the name each is addressed by, in one total
    /// order for the same reason as [`ComAmazonawsAmplifygen3OmegaState::apps`].
    pub environments: BTreeMap<String, Environment>,
    /// The ONE identity provider configuration this app signs its users in with, absent
    /// until `PutIdentityProviderConfig` sets one: the configuration is addressed by the
    /// app alone (`GET /apps/{AppName}/identity-provider-config`), so an app holds at
    /// most one and a read of an app that holds none reports that it has none.
    pub identity_provider: Option<identity_provider::IdentityProvider>,
}

impl App {
    /// The environment `environment_name` addresses within this app.
    pub fn environment(&self, environment_name: &str) -> Option<&Environment> {
        self.environments.get(environment_name)
    }

    /// The app's `WafConfigs` as a read reports them: absent while the app has no web
    /// ACL association, which is also what keeps the reported list inside
    /// `WafConfigList`'s own `@length(min: 1, max: 1)`.
    pub fn reported_waf_configs(&self) -> Option<Vec<WafConfig>> {
        (!self.waf_configs.is_empty()).then(|| self.waf_configs.clone())
    }

    /// The app's `Backend` as a read reports it at `now`: absent for a frontend-only
    /// app, and otherwise carrying the status the clock has made due.
    pub fn reported_backend(&self, now: SystemTime) -> Option<AppBackend> {
        self.backend
            .as_ref()
            .map(|backend| backend.reported(now))
    }
}

/// An app's backend.
///
/// Its own record rather than the reported `AppBackend` shape, because the status a read
/// reports is not stored: it is whichever side of [`Backend::ready_at`] the clock is on.
#[derive(Debug, Clone)]
pub struct Backend {
    /// The directory the backend's migration files live in, never empty: an empty
    /// request value resets it to [`DEFAULT_MIGRATIONS_DIRECTORY`].
    pub migrations_directory: String,
    /// The instant from which the backend reports [`BACKEND_STATUS_READY`]. Stored,
    /// never slept on.
    pub ready_at: SystemTime,
}

impl Backend {
    /// This backend as a read reports it at `now`.
    ///
    /// The status is the transition the CLOCK owes — `CREATING` until
    /// [`Self::ready_at`], `READY` from then on — so a read performs no transition of
    /// its own and two reads at the same instant agree.
    fn reported(&self, now: SystemTime) -> AppBackend {
        AppBackend {
            migrations_directory: Some(self.migrations_directory.clone()),
            status: Some(
                if now < self.ready_at {
                    BACKEND_STATUS_CREATING
                } else {
                    BACKEND_STATUS_READY
                }
                .to_string(),
            ),
            // "The usage of the backend's databases. Absent when the usage can't be
            // read." Nothing has deployed to this backend, so there is no usage to
            // report.
            database_usage: None,
        }
    }
}

/// One environment of one app, as the operations that read it report it.
#[derive(Debug, Clone)]
pub struct Environment {
    /// The app that holds this environment.
    pub app_name: String,
    /// The name this environment is addressed by within its app.
    pub environment_name: String,
    /// The ARN minted for it, from [`environment_arn`].
    pub environment_arn: String,
    /// `EnvironmentType`: `PRODUCTION` or `PREVIEW` for an environment `CreateApp`
    /// created with the app, [`ENVIRONMENT_TYPE_CUSTOM`] for one `CreateEnvironment`
    /// added.
    pub environment_type: String,
    /// The IAM role the environment runs under.
    pub environment_role_arn: String,
    /// The permission mode of that role.
    pub environment_role_permission_mode: Option<String>,
    /// The branches the environment deploys, absent for an app with no source
    /// repository.
    pub source_config: Option<EnvironmentSourceConfig>,
    /// The environment's gradual-rollout settings, which every environment has: one the
    /// create request named, or [`DEFAULT_ROLLOUT_PRESET`].
    pub gradual_rollout_config: GradualRolloutConfig,
    /// The environment's web hosting settings, which every environment has: it delivers
    /// its access logs ([`access_log_delivery`]) whatever its create request named.
    pub web: EnvironmentWebConfig,
    /// The AWS WAF log delivery settings the environment carries. Empty until an update
    /// states one, which is what makes a read omit `WafLogConfigs` ("Omitted when the
    /// environment has no WAF log configuration").
    pub waf_log_configs: Vec<WafLogConfig>,
    /// The environment's backend settings, present only when the app has a backend.
    pub backend: Option<EnvironmentBackend>,
    /// The VPC connectors the environment's build and compute use, each absent while no
    /// connector is attached to that side.
    pub network_config: EnvironmentNetworkConfig,
    /// The tags the environment carries.
    pub tags: BTreeMap<String, String>,
    /// When the environment was created.
    pub created_at: SystemTime,
    /// When the environment last changed, kept like [`App::updated_at`].
    pub updated_at: SystemTime,
    /// The ONE access control configuration this environment is governed by, absent until
    /// `EnableAccessControl` puts one in place and again once a disable has settled: the
    /// configuration is addressed by the app and the environment alone
    /// (`GET /apps/{AppName}/environments/{EnvironmentName}/access-control`), so an
    /// environment holds at most one and a read of an environment holding none reports that
    /// access control is not enabled on it ([`access_control`]).
    pub access_control: Option<access_control::AccessControl>,
    /// The branches of this environment's backend, keyed by the name each is addressed by,
    /// in one total order for the same reason as [`App::environments`].
    ///
    /// Empty until something creates one, which is what makes a read addressed to a branch of
    /// this environment report that the branch does not exist ([`branches`]).
    pub branches: BTreeMap<String, Branch>,
}

impl Environment {
    /// The environment's `WafLogConfigs` as a read reports them: absent while no AWS WAF
    /// log configuration has been stated for it, which is also what keeps the reported
    /// list inside `WafLogConfigList`'s own `@length(min: 1, max: 1)`.
    pub fn reported_waf_log_configs(&self) -> Option<Vec<WafLogConfig>> {
        (!self.waf_log_configs.is_empty()).then(|| self.waf_log_configs.clone())
    }

    /// This environment's REPRESENTATION: the member set `GetEnvironmentResponse` models
    /// (`smithy_query query="operation" operation="GetEnvironment"`), built from what is
    /// stored right now.
    ///
    /// Derived here rather than in each handler, so every operation that answers with an
    /// environment — the read of it, and the update that has just changed it — reports one
    /// stored environment identically.
    pub fn reported(&self) -> GetEnvironmentOutput {
        GetEnvironmentOutput {
            app_name: self.app_name.clone(),
            environment_name: self.environment_name.clone(),
            environment_arn: self.environment_arn.clone(),
            r#type: self.environment_type.clone(),
            environment_role_arn: self.environment_role_arn.clone(),
            environment_role_permission_mode: self.environment_role_permission_mode.clone(),
            source_config: self.source_config.clone(),
            // "Omitted when the environment has no WAF log configuration", which is every
            // environment until `UpdateEnvironment` states one — and what keeps the
            // reported list inside `WafLogConfigList`'s own `@length(min: 1, max: 1)`.
            waf_log_configs: self.reported_waf_log_configs(),
            gradual_rollout_config: Some(self.gradual_rollout_config.clone()),
            web: Some(self.web.clone()),
            backend: self.backend.clone(),
            network_config: Some(self.network_config.clone()),
            created_at: wire_timestamp(self.created_at),
            updated_at: Some(wire_timestamp(self.updated_at)),
        }
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAmplifygen3OmegaState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAmplifygen3OmegaState>)
}

// =============================================================================
// ARNs, names and instants
// =============================================================================

/// The ARN of the app named `app_name`:
/// `arn:aws:amplifygen3:<region>:<account>:app/<AppName>`.
///
/// The form the model's own ARN patterns describe: `BranchArn` is
/// `^arn:(aws|aws-cn|aws-us-gov):amplifygen3:[a-z0-9-]+:[0-9]{12}:app/<app>/environment/<environment>/branch/<branch>$`
/// (`smithy_query shape=BranchArn`), so an app's own ARN is the `app/<AppName>` prefix
/// of it and an environment's is that plus `/environment/<EnvironmentName>`.
pub fn app_arn(region: &str, app_name: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, region, &format!("app/{app_name}"))
}

/// The ARN of the environment named `environment_name` under the app whose ARN is
/// `app_arn`: that ARN plus `/environment/<EnvironmentName>`. See [`app_arn`].
pub fn environment_arn(app_arn: &str, environment_name: &str) -> String {
    format!("{app_arn}/environment/{environment_name}")
}

/// The name of the environment `CreateApp` creates for `environment_type`.
///
/// `DefaultEnvironmentConfiguration` carries no name member — it names only the
/// environment's TYPE (`smithy_query shape=DefaultEnvironmentConfiguration`) — so the
/// service names each of the two environments it creates after the type it is for,
/// lowercased, which is a name a caller can address and which satisfies both
/// `EnvironmentName`'s `@length(min: 1, max: 40)` and the environment segment of
/// [`app_arn`]'s pattern.
pub fn default_environment_name(environment_type: &str) -> String {
    environment_type.to_ascii_lowercase()
}

/// Whether `name` is a name this service's ARNs can carry: the charset the model's own
/// ARN patterns give the app and environment segments,
/// `[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?` (`smithy_query shape=BranchArn`).
///
/// Checked by hand because this crate carries no regex engine. `AppName` and
/// `EnvironmentName` are modelled by LENGTH alone, so the boundary validator cannot
/// reach this rule and the handler that mints the ARN is where it is enforced: a name
/// outside it would make an ARN no reader of this service's resources can match, and a
/// name carrying `/` would address a path no route resolves.
pub fn is_arn_safe_name(name: &str) -> bool {
    // One pass over the characters, nothing collected: the name is request-controlled,
    // so this allocates nothing per call.
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    // The last character is bounded exactly like the first; for a one-character name it
    // IS the first, which is already checked.
    if name
        .chars()
        .next_back()
        .is_some_and(|last| !last.is_ascii_alphanumeric())
    {
        return false;
    }
    // Everything after the first may also carry a hyphen or an underscore.
    characters.all(|character| {
        character.is_ascii_alphanumeric() || character == '_' || character == '-'
    })
}

/// The region to mint this request's ARNs in: the region of the caller's SigV4
/// credential scope, or [`DEFAULT_REGION`] when the request is unsigned or scoped to a
/// region outside the `[a-z0-9-]+` the model's ARN patterns allow there.
///
/// The grammar itself is not restated here: it is
/// [`::service_common::arn::region_label`], the one place this workspace states what a
/// well-formed region label is, so a value this service puts in an ARN is held to the
/// same rule every other service holds one to.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .filter(|scope| ::service_common::arn::region_label(&scope.region).is_some())
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// "Now", as an instant the store holds.
pub fn now() -> SystemTime {
    SystemTime::now()
}

/// How much of a second a `Timestamp` member carries on the wire: thousandths.
///
/// Every timestamp this service answers targets `Timestamp`, which restJson1 carries as
/// epoch seconds with a fraction, and the finest fraction AWS states one at is the
/// millisecond — while an instant read off the host clock counts in nanoseconds.
const NANOS_PER_WIRE_FRACTION: u32 = 1_000_000;

/// `instant` as a `Timestamp` member carries it, truncated to the precision the encoding
/// states so a reader parsing it reads the instant this service recorded.
pub fn wire_timestamp(instant: SystemTime) -> ::aws_smithy_types::DateTime {
    let unrounded = ::aws_smithy_types::DateTime::from(instant);
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        unrounded.secs(),
        unrounded.subsec_nanos() / NANOS_PER_WIRE_FRACTION * NANOS_PER_WIRE_FRACTION,
    )
}

// =============================================================================
// Continuation tokens
//
// ONE encode/decode pair for every paginated read of this service, so a token any
// listing issues is read back the same way and a listing refuses a token issued for
// another sequence.
// =============================================================================

/// How the sequence a cursor belongs to is separated from the cursor inside a token: a
/// unit separator, which no sequence name and no resource name of this service carries.
const TOKEN_FIELD_SEPARATOR: char = '\u{1f}';

/// The `NextToken` a listing of `sequence` hands back to resume after `cursor`.
///
/// Opaque and AUTHENTICATED: the cursor travels inside the token under the HMAC the
/// store's own key puts over it, so a caller cannot name a position the service never
/// offered, and the sequence it belongs to travels as a fixed-width digest so the token
/// a listing issues is the same size whatever the request asked for.
pub fn encode_next_token(key: &PageTokenKey, sequence: &str, cursor: &str) -> String {
    page_token(
        key,
        &format!(
            "{}{TOKEN_FIELD_SEPARATOR}{cursor}",
            scope_digest(sequence)
        ),
    )
}

/// The cursor a token of `sequence` resumes after, or `None` for any value this store
/// did not issue for that sequence: one it did not mint at all, and one it minted for
/// another listing. The caller refuses such a token rather than restarting its listing
/// somewhere else.
pub fn decode_next_token(key: &PageTokenKey, sequence: &str, token: &str) -> Option<String> {
    let payload = page_cursor(key, token)?;
    let (issued_for, cursor) = payload.split_once(TOKEN_FIELD_SEPARATOR)?;
    (issued_for == scope_digest(sequence)).then(|| cursor.to_string())
}

/// The sequence `ListApps` pages over: every app this store holds.
pub fn apps_sequence() -> String {
    "apps".to_string()
}

/// The sequence `ListSourceUploads` pages over: every source upload this store holds. Its
/// own sequence, so a token one listing issues is refused by the other.
pub fn source_uploads_sequence() -> String {
    "source-uploads".to_string()
}

/// The sequence `ListAccessControls` pages over: the access control configurations of ONE
/// app, one per environment that has one. Its own sequence, carrying the app for the same
/// reason as [`environments_sequence`].
pub fn access_controls_sequence(app_name: &str) -> String {
    format!("apps/{app_name}/access-controls")
}

/// The sequence `ListEnvironments` pages over: the environments of ONE app.
///
/// The app's name is part of the sequence, so a token one app's listing issued names no
/// position in another app's listing and is refused there rather than resuming a walk
/// over a different collection.
pub fn environments_sequence(app_name: &str) -> String {
    format!("apps/{app_name}/environments")
}

/// The sequence `ListRepositories` pages over: the repositories ONE connected Git provider
/// account exposes.
///
/// The provider and the owner are part of the sequence, for the same reason an app's name is
/// part of [`environments_sequence`]: the repositories of one connected account are a
/// different listing from those of another, so a token issued while walking one account
/// names no position in the other and is refused there.
pub fn repositories_sequence(provider: &str, owner: &str) -> String {
    format!("git-connections/{provider}/{owner}/repositories")
}

/// The sequence `ListPlanViolations` pages over: the violations the account's resources
/// raise against ONE target plan.
///
/// The plan is part of the sequence, for the same reason an app's name is part of
/// [`environments_sequence`]: the violations against one tier are a different listing from
/// those against another, so a token issued while walking one tier names no position in the
/// other and is refused there.
pub fn plan_violations_sequence(target_plan: &str) -> String {
    format!("plan-violations/{target_plan}")
}

/// The page size a listing serves: what the request asked for, or [`MAX_PAGE_SIZE`]
/// when it asked for nothing. `MaxResults` is modelled `@range(min: 1, max: 50)`, which
/// the boundary validator already enforces.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize
}

// =============================================================================
// Request values as the store holds them
//
// Written once here rather than in each handler, so `CreateApp` and the reads that
// report what it stored cannot disagree about one request value.
// =============================================================================

/// The app source an app stores for `request`.
///
/// `ProductionBranch` is deliberately dropped: "CreateApp uses this only to set the
/// branch patterns of the Production and Preview environments that it creates. The app
/// doesn't store it." (`smithy_query shape=AppGitHubSourceRequest`, member
/// `ProductionBranch`) — [`default_environment_source`] is what uses it.
pub fn stored_app_source(request: &AppSourceConfigRequest) -> AppSourceConfig {
    match request {
        AppSourceConfigRequest::GitHubSource(source) => {
            AppSourceConfig::GitHubSource(AppGitHubSource {
                repository_url: source.repository_url.clone(),
            })
        }
        AppSourceConfigRequest::GitLabSource(source) => {
            AppSourceConfig::GitLabSource(AppGitLabSource {
                repository_url: source.repository_url.clone(),
                owner: source.owner.clone(),
            })
        }
    }
}

/// The production branch `request` names, which the two default environments track.
pub fn production_branch(request: &AppSourceConfigRequest) -> String {
    match request {
        AppSourceConfigRequest::GitHubSource(source) => source.production_branch.clone(),
        AppSourceConfigRequest::GitLabSource(source) => source.production_branch.clone(),
    }
}

/// The source settings `CreateApp` gives the environment of `environment_type` it
/// creates: the production branch for the PRODUCTION environment, and every branch for
/// the PREVIEW one, each with the Git event that deploys it. `None` for an app created
/// without a source repository, which has no branches to track.
pub fn default_environment_source(
    source: Option<&AppSourceConfigRequest>,
    environment_type: &str,
) -> Option<EnvironmentSourceConfig> {
    let source = source?;
    let (patterns, event) = if environment_type == APP_ENVIRONMENT_TYPE_PRODUCTION {
        (
            vec![production_branch(source)],
            DEPLOYMENT_TRIGGER_EVENT_PUSH,
        )
    } else {
        (
            vec![PREVIEW_BRANCH_MATCH_PATTERN.to_string()],
            DEPLOYMENT_TRIGGER_EVENT_PULL_REQUEST,
        )
    };
    Some(EnvironmentSourceConfig::GitSource(EnvironmentGitSource {
        branch_match_patterns: patterns,
        deployment_trigger_events: Some(vec![event.to_string()]),
    }))
}

/// The web hosting settings an app stores for `request`, with every default applied —
/// see [`DEFAULT_INSTALL_COMMAND`].
///
/// `None` when the request names no web settings at all: an app's build settings are
/// the CALLER's, so until a request carries `Web` the app has none and a read of it
/// reports none. A request that carries `Web` has set a web configuration, and then the
/// commands it left unnamed take their defaults — `AppBuildConfig` makes them
/// `@required`, so the configuration an app HAS is always complete.
pub fn stored_app_web(request: Option<&AppWebConfigRequest>) -> Option<AppWebConfig> {
    request.map(|web| AppWebConfig {
        build_config: stored_build_config(web.build_config.as_ref()),
    })
}

/// The build settings an app stores for `request`, with every default applied.
fn stored_build_config(request: Option<&AppBuildConfigRequest>) -> AppBuildConfig {
    AppBuildConfig {
        install_command: request
            .and_then(|build| build.install_command.clone())
            .unwrap_or_else(|| DEFAULT_INSTALL_COMMAND.to_string()),
        build_command: request
            .and_then(|build| build.build_command.clone())
            .unwrap_or_else(|| DEFAULT_BUILD_COMMAND.to_string()),
        // The only build member the read leaves optional: an app whose source sits at
        // the root of the repository has no root directory to report.
        root_directory: request.and_then(|build| build.root_directory.clone()),
        output_directory: request
            .and_then(|build| build.output_directory.clone())
            .unwrap_or_else(|| DEFAULT_OUTPUT_DIRECTORY.to_string()),
    }
}

/// The wire name of the first build setting a CREATE request names as a blank value,
/// or `None` when every setting it names carries something.
///
/// `AppBuildConfigRequest` gives all four settings `@length(min: 1)`
/// (`smithy_query shape=AppBuildConfigRequest`), so none of them may arrive empty — the
/// boundary validator refuses the empty string itself — and a value of nothing but
/// whitespace is a command with nothing in it just the same. The name answered is the
/// member as the wire carries it, which is what the refusal names.
pub fn blank_created_build_setting(request: &AppBuildConfigRequest) -> Option<&'static str> {
    first_blank_setting(&[
        ("installCommand", request.install_command.as_deref()),
        ("buildCommand", request.build_command.as_deref()),
        ("rootDirectory", request.root_directory.as_deref()),
        ("outputDirectory", request.output_directory.as_deref()),
    ])
}

/// The first of `settings` that is named and carries nothing but whitespace: one pass, in
/// the order the model lists the members, so a request naming two of them is refused for
/// the first.
fn first_blank_setting(settings: &[(&'static str, Option<&str>)]) -> Option<&'static str> {
    settings
        .iter()
        .find(|(_, value)| value.is_some_and(|value| value.trim().is_empty()))
        .map(|(member, _)| *member)
}

/// The build settings an UPDATE applies, or the wire name of the first setting it failed
/// to name.
///
/// An update that names `BuildConfig` REPLACES the app's build settings rather than
/// patching them: `AppBuildConfig` makes `InstallCommand`, `BuildCommand` and
/// `OutputDirectory` `@required` (`smithy_query shape=AppBuildConfig`), so each of them
/// must arrive with something in it — a setting the request omits, leaves empty or fills
/// with nothing but whitespace is refused, naming that member. `RootDirectory` is the one
/// setting an update may clear: `AppUpdateBuildConfigRequest` gives it `@length(min: 0)`
/// while the member a read reports keeps `@length(min: 1)`, so a request that omits it or
/// names it blank leaves the app with none.
pub fn updated_build_config(
    request: &AppUpdateBuildConfigRequest,
) -> Result<AppBuildConfig, &'static str> {
    Ok(AppBuildConfig {
        install_command: required_build_setting("installCommand", &request.install_command)?,
        build_command: required_build_setting("buildCommand", &request.build_command)?,
        root_directory: request
            .root_directory
            .as_deref()
            .filter(|directory| !directory.trim().is_empty())
            .map(str::to_string),
        output_directory: required_build_setting("outputDirectory", &request.output_directory)?,
    })
}

/// `value` as a required build setting carries it, or `member` as the name of the setting
/// the request failed to name.
fn required_build_setting<'a>(
    member: &'a str,
    value: &Option<String>,
) -> Result<String, &'a str> {
    value
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .ok_or(member)
}

/// The app source a stored app takes when an update names `request`: the repository it
/// names, or NO source at all for the union's `NoSource` member ("Removes the configured
/// source repository.", `smithy_query shape=AppUpdateSourceConfigRequest`, member
/// `NoSource`).
pub fn updated_app_source(request: &AppUpdateSourceConfigRequest) -> Option<AppSourceConfig> {
    match request {
        AppUpdateSourceConfigRequest::GitHubSource(source) => {
            Some(AppSourceConfig::GitHubSource(AppGitHubSource {
                repository_url: source.repository_url.clone(),
            }))
        }
        AppUpdateSourceConfigRequest::GitLabSource(source) => {
            Some(AppSourceConfig::GitLabSource(AppGitLabSource {
                repository_url: source.repository_url.clone(),
                owner: source.owner.clone(),
            }))
        }
        AppUpdateSourceConfigRequest::NoSource(_) => None,
    }
}

/// The backend an app stores for `request`, due to report [`BACKEND_STATUS_READY`] one
/// [`BACKEND_SETTLE_DELAY`] after `created_at`.
pub fn stored_backend(request: &AppBackendRequest, created_at: SystemTime) -> Backend {
    Backend {
        migrations_directory: stored_migrations_directory(request),
        ready_at: created_at + BACKEND_SETTLE_DELAY,
    }
}

/// The migrations directory a backend takes for `request`: the one it names, or
/// [`DEFAULT_MIGRATIONS_DIRECTORY`] when it names none or names the empty string
/// ("Specify an empty string to reset to the default.").
pub fn stored_migrations_directory(request: &AppBackendRequest) -> String {
    request
        .migrations_directory
        .as_deref()
        .filter(|directory| !directory.is_empty())
        .unwrap_or(DEFAULT_MIGRATIONS_DIRECTORY)
        .to_string()
}

/// The backend settings an environment stores for `request`.
///
/// `None` when the app has no backend: "The backend settings for the environment.
/// Present only when the app has a backend." An app that HAS one gives every
/// environment a backend, defaulted when the request named nothing: "If you omit this,
/// the default authentication settings and the plan's default database settings are
/// used."
pub fn stored_environment_backend(
    app_has_backend: bool,
    request: Option<&EnvironmentBackendConfigRequest>,
) -> Option<EnvironmentBackend> {
    if !app_has_backend {
        return None;
    }
    Some(EnvironmentBackend {
        auth: request.and_then(|backend| backend.auth.clone()),
        database: request
            .and_then(|backend| backend.database.as_ref())
            .map(stored_database_config),
        // The delivery settings for the environment's database logs, which nothing has
        // configured yet.
        database_log_config: None,
    })
}

/// The database settings an environment stores for `request`.
fn stored_database_config(request: &DatabaseConfigRequest) -> DatabaseConfig {
    DatabaseConfig {
        max_backend_capacity_units: request.max_backend_capacity_units,
        backup_retention_days: request.backup_retention_days,
    }
}

/// The web hosting settings an environment stores for `request`, delivering its access
/// logs as `access_log_config` says.
///
/// ALWAYS present, whatever the request named: every environment delivers its access
/// logs ([`access_log_delivery`]), routes its alias and protects against version skew,
/// so every environment has a complete set of web hosting settings to report, and what a
/// request may state is which of them differ from the defaults this service applies.
pub fn stored_environment_web(
    request: Option<&EnvironmentWebConfigRequest>,
    access_log_config: AccessLogConfig,
) -> EnvironmentWebConfig {
    EnvironmentWebConfig {
        access_log_config: Some(access_log_config),
        environment_alias_config: Some(
            request
                .and_then(|web| web.environment_alias_config.clone())
                .unwrap_or_else(default_alias_config),
        ),
        skew_protection_config: Some(
            request
                .and_then(|web| web.skew_protection_config.clone())
                .unwrap_or_else(default_skew_protection_config),
        ),
    }
}

/// The alias routing an environment is created with when its create request names none:
/// [`DEFAULT_ALIAS_ROUTING_MODE`].
fn default_alias_config() -> EnvironmentAliasConfig {
    EnvironmentAliasConfig {
        routing_mode: Some(DEFAULT_ALIAS_ROUTING_MODE.to_string()),
    }
}

/// The version skew protection an environment is created with when its create request
/// names none: on, with the cookie age of
/// [`DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS`].
fn default_skew_protection_config() -> SkewProtectionConfig {
    SkewProtectionConfig {
        status: Some(SKEW_PROTECTION_ENABLED.to_string()),
        cookie_max_age_seconds: Some(DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS),
    }
}

/// The gradual-rollout schedule an environment stores for `request`: the one it names,
/// or [`DEFAULT_ROLLOUT_PRESET`] when it names none. Every environment has one, so a
/// read reports the schedule in force rather than nothing.
pub fn stored_gradual_rollout(request: Option<GradualRolloutConfig>) -> GradualRolloutConfig {
    request.unwrap_or_else(|| {
        GradualRolloutConfig::PresetConfig(PresetConfig {
            preset: DEFAULT_ROLLOUT_PRESET.to_string(),
        })
    })
}

/// The VPC settings an environment stores for `request`.
///
/// ALWAYS present: an environment's build and compute each either reach a VPC through a
/// network connector or reach none, so the settings exist from the moment the
/// environment does and name a connector per side only once one is attached. A request
/// naming neither side leaves both unnamed, which is the network configuration of an
/// environment with no VPC access.
pub fn stored_environment_network(
    request: Option<&EnvironmentNetworkConfigRequest>,
) -> EnvironmentNetworkConfig {
    EnvironmentNetworkConfig {
        build_network_connector_arn: request
            .and_then(|network| network.build_network_connector_arn.clone()),
        compute_network_connector_arn: request
            .and_then(|network| network.compute_network_connector_arn.clone()),
    }
}

/// The tags a resource stores for `request`: an absent map is no tags.
pub fn stored_tags(
    request: Option<&std::collections::HashMap<String, String>>,
) -> BTreeMap<String, String> {
    request
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

// =============================================================================
// Refusal wording
//
// The message of a refusal is part of the contract, so each sentence this service
// states is written ONCE here and interpolated with values taken from the request and
// from what is stored.
// =============================================================================

/// The `ResourceNotFoundException` message for an app name this service holds no app
/// under — never created, or deleted since.
///
/// The sentence names the resource class, quotes the name the request carried and ends
/// with the state it reports; the name is the only variable part.
pub fn app_not_found_message(app_name: &str) -> String {
    format!("App with name '{app_name}' not found")
}

/// The `ResourceNotFoundException` message for an environment name the app that was
/// asked for does not have.
///
/// An environment lives inside an app, so the sentence names the resource class, quotes
/// the name the request carried, states that it was not found and names the app it was
/// looked for in; the two names are its only variable parts.
pub fn environment_not_found_message(app_name: &str, environment_name: &str) -> String {
    format!("Environment with name '{environment_name}' not found in app '{app_name}'")
}

/// The `ResourceNotFoundException` message for an ARN this service holds no resource
/// under — of another service, region or account, never created, or deleted since.
///
/// The tagging surface addresses its resource by ARN rather than by name, so the
/// sentence names the resource class the request reached, quotes the ARN it carried and
/// ends with the state it reports, like the name-addressed refusals beside it; the ARN
/// is its only variable part.
pub fn resource_not_found_message(resource_arn: &str) -> String {
    format!("Resource with ARN '{resource_arn}' not found")
}

/// The `ResourceNotFoundException` message for an environment that has no access control
/// configuration — never enabled, or disabled since.
///
/// Recorded behavior: the sentence names the environment and the app the request
/// addressed, in that order, and they are its only variable parts.
pub fn access_control_not_enabled_message(app_name: &str, environment_name: &str) -> String {
    format!(
        "Access control is not enabled on environment '{environment_name}' in app \
         '{app_name}'."
    )
}

/// The `ConflictException` message for an `EnableAccessControl` naming an environment that
/// already has an access control configuration: enabling is what PUTS one in place, so a
/// second enable conflicts with the state the environment is already in.
pub fn access_control_already_enabled_message(app_name: &str, environment_name: &str) -> String {
    format!(
        "Access control is already enabled on environment '{environment_name}' in app \
         '{app_name}'."
    )
}

/// The `ConflictException` message for a `CreateApp` naming an app that already exists: the
/// member's own value, quoted, and the fixed text AWS words that conflict with.
pub fn app_exists_message(app_name: &str) -> String {
    format!("App with name '{app_name}' already exists")
}

/// The `ConflictException` message for a `CreateEnvironment` naming an environment the
/// app already has: the resource class, the member's own value, quoted, the state that
/// conflicts, and the app the environment was addressed in.
pub fn environment_exists_message(app_name: &str, environment_name: &str) -> String {
    format!("Environment with name '{environment_name}' already exists in app '{app_name}'")
}

/// The `ValidationException` message for a build setting a request leaves with nothing in
/// it — omitted where it is required, or filled with nothing but whitespace — which
/// `member` names as the wire carries it.
pub fn blank_build_setting_message(member: &str) -> String {
    format!("buildConfig.{member} must not be empty")
}

/// The `ValidationException` message for backend settings on an environment of an app
/// that has no backend: "You can specify Auth and Database only when the app has a
/// backend. An app without a backend can specify this only to turn off backend log
/// delivery." (`smithy_query query="operation" operation="UpdateEnvironment"`, member
/// `Backend`), and the same requirement on the create path ("You can specify this only
/// when the app has a backend.").
pub fn backend_without_app_backend_message(app_name: &str) -> String {
    format!(
        "Backend settings cannot be applied to an environment of {app_name}, which has no backend."
    )
}

/// The `ValidationException` message for an update that raises an environment role's
/// permission mode without naming, in the same request, the role the mode applies to.
pub fn permission_mode_requires_role_arn_message(permission_mode: &str) -> String {
    format!(
        "Setting environmentRolePermissionMode to {permission_mode} requires environmentRoleArn \
         in the same request. Add the environment's role ARN and try again."
    )
}

/// The `ValidationException` message for a name outside the charset
/// [`is_arn_safe_name`] accepts.
pub fn invalid_name_message(member: &str, name: &str) -> String {
    format!(
        "{member} must begin and end with a letter or a number and may otherwise contain \
         only letters, numbers, hyphens and underscores; got {name}."
    )
}

/// The `ValidationException` message for a `NextToken` this store did not issue for the
/// listing replaying it.
pub fn invalid_next_token_message(operation: &str) -> String {
    format!(
        "NextToken is not valid. Use the NextToken value from a previous {operation} response."
    )
}

/// The `ServiceQuotaExceededException` message for a create the store's own ceiling
/// stops.
pub fn too_many_apps_message() -> String {
    format!("This account holds the maximum of {MAX_APPS} apps. Delete one before creating another.")
}

/// The `ServiceQuotaExceededException` message for an environment the app's own ceiling
/// stops.
pub fn too_many_environments_message(app_name: &str) -> String {
    format!(
        "The app {app_name} holds the maximum of {MAX_ENVIRONMENTS_PER_APP} environments. \
         Delete one before creating another."
    )
}

/// The `InternalServerException` message for this service mounted on an engine that
/// holds no state for it.
pub fn state_unavailable_message() -> String {
    "amplifygen3 state is unavailable on this engine".to_string()
}
