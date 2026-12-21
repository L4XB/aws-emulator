// SPDX-License-Identifier: CC0-1.0

//! The data quality EVALUATION CONFIGURATIONS this account holds: the standing instruction
//! that evaluates a catalog, a database or a table, as `CreateDataQualityEvaluationConfig`
//! registers it and every reader of one reports it.
//!
//! A configuration is addressed by `Name` alone — `GetDataQualityEvaluationConfig`,
//! `UpdateDataQualityEvaluationConfig` and `DeleteDataQualityEvaluationConfig` carry no
//! `CatalogId` — and "the name must be unique within your account"
//! (`CreateDataQualityEvaluationConfigRequest$Name`), so the records live per account beside
//! the catalog tree, exactly as the data quality RULESETS they evaluate tables with do.
//!
//! Every member of the modelled `GetDataQualityEvaluationConfigResponse` is held on the
//! record, so a read serves what the create stored and computes nothing of its own; the
//! members the create leaves out are stored as the DEFAULT its documentation states, so the
//! answer a reader gives is the configuration the evaluations actually run under rather than
//! a hole the reader fills differently each time.

use super::*;

/// Ceiling on the data quality evaluation configurations this emulator will hold, for the
/// same reason as [`MAX_DATA_QUALITY_RULESETS`]: `CreateDataQualityEvaluationConfig` writes a
/// record any caller can reach, so the number of records one process will hold is bounded
/// here. A create past it is refused with that operation's own modelled
/// `ResourceNumberLimitExceededException`.
pub const MAX_DATA_QUALITY_EVALUATION_CONFIGS: usize = 1_000;

/// The evaluation run mode every answer about a configuration reports: "the evaluation run
/// mode of the configuration's results, which is EVALUATION_CONFIG"
/// (`CreateDataQualityEvaluationConfigResponse$EvaluationRunMode`) — the value of the
/// modelled `DataQualityEvaluationRunMode` enum that names a run a configuration drove, as
/// against the `ON_DEMAND` a `StartDataQualityRulesetEvaluationRun` produces.
pub const EVALUATION_CONFIG_RUN_MODE: &str = "EVALUATION_CONFIG";

/// The trigger a configuration evaluates on when the create names none: "The default is
/// ONCE" (`CreateDataQualityEvaluationConfigRequest$Triggers`).
pub const DEFAULT_EVALUATION_CONFIG_TRIGGER: &str = "ONCE";

/// The built-in ruleset a configuration profiles its tables with when the create names
/// neither a `RulesetName` nor a `ManagedRulesetName`: "a built-in ruleset that profiles each
/// table, used when RulesetName is not set. The default is SIMPLE"
/// (`CreateDataQualityEvaluationConfigRequest$ManagedRulesetName`).
pub const DEFAULT_EVALUATION_CONFIG_MANAGED_RULESET: &str = "SIMPLE";

/// The number of G.1X workers a run uses when the create names none: "The number of G.1X
/// workers to be used in the run. The default is 5"
/// (`CreateDataQualityEvaluationConfigRequest$NumberOfWorkers`).
pub const DEFAULT_EVALUATION_CONFIG_WORKERS: i32 = 5;

/// The timeout a run is terminated at when the create names none, in MINUTES: "The default
/// is 2,880 minutes (48 hours)" (`CreateDataQualityEvaluationConfigRequest$Timeout`).
pub const DEFAULT_EVALUATION_CONFIG_TIMEOUT_MINUTES: i32 = 2_880;

/// One stored data quality evaluation configuration: what the create registered under a
/// name, plus the two instants only the server sets.
///
/// `PauseRuns` is held here although no create carries it, because it is a member of the
/// configuration every READER reports (`GetDataQualityEvaluationConfigResponse$PauseRuns`)
/// and the update is what moves it: a configuration starts running, so a freshly created one
/// is not paused.
#[derive(Debug, Clone)]
pub struct DataQualityEvaluationConfigEntry {
    /// "A name for the data quality evaluation configuration", which is also its key in
    /// [`ComAmazonawsGlueAwsglueState::data_quality_evaluation_configs`].
    pub name: String,
    /// "The Glue Data Catalog hierarchical level that the configuration applies to",
    /// one of the modelled `DataQualityEvaluationConfigLevel` values.
    pub level: String,
    /// "The catalog, database, or table that the configuration applies to, as specified by
    /// Level", stored exactly as the create described it.
    pub data_source: DataQualityEvaluationConfigDataSource,
    /// "The name of a Data Quality Definition Language (DQDL) ruleset ... to evaluate tables
    /// with", absent for a configuration that profiles with a built-in ruleset instead.
    pub ruleset_name: Option<String>,
    /// "A built-in ruleset that profiles each table, used when RulesetName is not set":
    /// the value the create named, or [`DEFAULT_EVALUATION_CONFIG_MANAGED_RULESET`] where it
    /// named no ruleset of either kind. Absent for a configuration that names its own DQDL
    /// ruleset, since the two are exclusive.
    pub managed_ruleset_name: Option<String>,
    /// "When the configuration evaluates tables", at least one trigger: the create's own
    /// list, or [`DEFAULT_EVALUATION_CONFIG_TRIGGER`] where it named none.
    pub triggers: Vec<String>,
    /// "A cron or rate expression, in UTC, for the SCHEDULE trigger", absent for a
    /// configuration with no schedule to run on.
    pub schedule_expression: Option<String>,
    /// "The time from which the schedule runs, inclusive", as the create stated it — a client
    /// instant, kept exactly as sent rather than re-stamped.
    pub start_at: Option<::aws_smithy_types::DateTime>,
    /// "The time at which the schedule stops running, exclusive", likewise.
    pub end_at: Option<::aws_smithy_types::DateTime>,
    /// "Specifies whether evaluations are paused": false for a configuration the create just
    /// registered, since the triggers it names take effect straight away.
    pub pause_runs: bool,
    /// "The IAM role that evaluations assume", as the create named it — a role name or a
    /// role ARN, kept in the spelling it was sent in.
    pub role: String,
    /// "The number of G.1X workers to be used in the run"
    /// ([`DEFAULT_EVALUATION_CONFIG_WORKERS`] where the create named none).
    pub number_of_workers: i32,
    /// "The timeout for a run in minutes"
    /// ([`DEFAULT_EVALUATION_CONFIG_TIMEOUT_MINUTES`] where the create named none).
    pub timeout: i32,
    /// "Additional run options you can specify for an evaluation run", as sent.
    pub additional_run_options: Option<DataQualityEvaluationConfigAdditionalRunOptions>,
    /// "A map of reference strings to additional data sources you can specify for an
    /// evaluation run", as sent.
    pub additional_data_sources: HashMap<String, DataSource>,
    /// The create's `Tags`, which no reader of a configuration models.
    pub tags: HashMap<String, String>,
    /// The `ClientToken` the create carried, which is what makes a RETRY of that create
    /// answer the stored configuration instead of the duplicate-name refusal.
    pub client_token: Option<String>,
    /// "The time when the configuration was created", set by the create that stored it and
    /// never moved afterwards.
    pub created_on: SystemTime,
    /// "The time when the configuration was last modified": the instant of the most recent
    /// write to this record, which for a configuration nothing has updated is the instant it
    /// was created.
    pub last_modified_on: SystemTime,
}

impl DataQualityEvaluationConfigEntry {
    /// Build a stored configuration from a `CreateDataQualityEvaluationConfig` request served
    /// at `now`.
    ///
    /// Every member the request carries is stored as sent; every member it leaves out is
    /// stored as the default its documentation states, so what a reader reports is the
    /// configuration the evaluations run under.
    pub fn from_create_input(
        input: &CreateDataQualityEvaluationConfigInput,
        now: SystemTime,
    ) -> Self {
        Self {
            name: input.name.clone(),
            level: input.level.clone(),
            data_source: input.data_source.clone(),
            ruleset_name: input.ruleset_name.clone(),
            managed_ruleset_name: managed_ruleset_of(input),
            triggers: input.triggers.clone().unwrap_or_else(|| {
                vec![DEFAULT_EVALUATION_CONFIG_TRIGGER.to_string()]
            }),
            schedule_expression: input.schedule_expression.clone(),
            start_at: input.start_at,
            end_at: input.end_at,
            pause_runs: false,
            role: input.role.clone(),
            number_of_workers: input
                .number_of_workers
                .unwrap_or(DEFAULT_EVALUATION_CONFIG_WORKERS),
            timeout: input
                .timeout
                .unwrap_or(DEFAULT_EVALUATION_CONFIG_TIMEOUT_MINUTES),
            additional_run_options: input.additional_run_options.clone(),
            additional_data_sources: input.additional_data_sources.clone().unwrap_or_default(),
            tags: input.tags.clone().unwrap_or_default(),
            client_token: input.client_token.clone(),
            created_on: now,
            last_modified_on: now,
        }
    }

    /// Whether this stored configuration is the one `input` asks to create, member for
    /// member.
    ///
    /// What makes a RETRY of a create idempotent is that it asks for the same resource, so a
    /// request that reuses a stored configuration's `ClientToken` while describing a
    /// different configuration is not that retry: the create is refused rather than having
    /// what it sent dropped behind a 200.
    ///
    /// Compared against the record a create of `input` WOULD store, so a member the request
    /// leaves out matches the DEFAULT the stored record holds for it: a retry that omits a
    /// defaulted member asks for the very same configuration.
    pub fn matches_create_input(&self, input: &CreateDataQualityEvaluationConfigInput) -> bool {
        let requested = Self::from_create_input(input, self.created_on);
        self.name == requested.name
            && self.level == requested.level
            && self.ruleset_name == requested.ruleset_name
            && self.managed_ruleset_name == requested.managed_ruleset_name
            && self.triggers == requested.triggers
            && self.schedule_expression == requested.schedule_expression
            && self.start_at == requested.start_at
            && self.end_at == requested.end_at
            && self.role == requested.role
            && self.number_of_workers == requested.number_of_workers
            && self.timeout == requested.timeout
            && self.tags == requested.tags
            && same_evaluation_config_data_source(&self.data_source, &requested.data_source)
            && same_evaluation_config_run_options(
                self.additional_run_options.as_ref(),
                requested.additional_run_options.as_ref(),
            )
            && same_data_source_map(
                &self.additional_data_sources,
                &requested.additional_data_sources,
            )
    }

    /// This stored configuration as one entry of a listing — "describes a data quality
    /// evaluation configuration" (`DataQualityEvaluationConfigListDetails`).
    ///
    /// Every member is read off this record, the same record the single-configuration read
    /// answers from, so a listing and a read can never disagree about one configuration. The
    /// listing's own data source shape carries the three members that ADDRESS the tables in
    /// scope and not the options they are read with, so the projection drops the rest rather
    /// than restating them.
    pub fn to_list_details(&self) -> DataQualityEvaluationConfigListDetails {
        DataQualityEvaluationConfigListDetails {
            name: Some(self.name.clone()),
            evaluation_run_mode: Some(EVALUATION_CONFIG_RUN_MODE.to_string()),
            created_on: Some(to_date_time(self.created_on)),
            last_modified_on: Some(to_date_time(self.last_modified_on)),
            level: Some(self.level.clone()),
            data_source: Some(DataQualityEvaluationConfigListDataSource {
                glue_tables: self.data_source.glue_tables.as_ref().map(|tables| {
                    DataQualityEvaluationConfigListGlueTables {
                        catalog_id: tables.catalog_id.clone(),
                        database_name: tables.database_name.clone(),
                        table_name_pattern: tables.table_name_pattern.clone(),
                    }
                }),
            }),
            ruleset_name: self.ruleset_name.clone(),
            managed_ruleset_name: self.managed_ruleset_name.clone(),
            pause_runs: Some(self.pause_runs),
        }
    }

    /// Apply an `UpdateDataQualityEvaluationConfig` request to this stored configuration,
    /// member by member, as served at `now`.
    ///
    /// Every member the request CARRIES replaces the stored one and every member it OMITS is
    /// preserved: "updates a data quality evaluation configuration" names no required member
    /// beyond the `Name` that addresses it, so the request is a patch over the configuration
    /// the create registered rather than a replacement for it.
    ///
    /// The two rulesets stay EXCLUSIVE across an update, because "specify either RulesetName
    /// or ManagedRulesetName, not both" is a property of the configuration and not of the one
    /// request that wrote it: naming one clears the other, so a configuration never reports
    /// two rulesets it would have to evaluate with. The members this request has no member
    /// for — the level, the creation instant, the create's tags and its client token — are not
    /// its to change. `LastModifiedOn` becomes `now`, since it is "the time when the
    /// configuration was last modified".
    pub fn apply_update(
        &mut self,
        input: &UpdateDataQualityEvaluationConfigInput,
        now: SystemTime,
    ) {
        if let Some(data_source) = input.data_source.as_ref() {
            self.data_source = data_source.clone();
        }
        match (&input.ruleset_name, &input.managed_ruleset_name) {
            (Some(ruleset), None) => {
                self.ruleset_name = Some(ruleset.clone());
                self.managed_ruleset_name = None;
            }
            (None, Some(managed)) => {
                self.managed_ruleset_name = Some(managed.clone());
                self.ruleset_name = None;
            }
            // A request naming both is refused before it reaches this record, and one naming
            // neither leaves the ruleset the configuration already evaluates with alone.
            _ => {}
        }
        if let Some(triggers) = input.triggers.as_ref() {
            self.triggers = triggers.clone();
        }
        if let Some(expression) = input.schedule_expression.as_ref() {
            self.schedule_expression = Some(expression.clone());
        }
        if let Some(start_at) = input.start_at {
            self.start_at = Some(start_at);
        }
        if let Some(end_at) = input.end_at {
            self.end_at = Some(end_at);
        }
        if let Some(paused) = input.pause_runs {
            self.pause_runs = paused;
        }
        if let Some(role) = input.role.as_ref() {
            self.role = role.clone();
        }
        if let Some(workers) = input.number_of_workers {
            self.number_of_workers = workers;
        }
        if let Some(timeout) = input.timeout {
            self.timeout = timeout;
        }
        if let Some(options) = input.additional_run_options.as_ref() {
            self.additional_run_options = Some(options.clone());
        }
        if let Some(sources) = input.additional_data_sources.as_ref() {
            self.additional_data_sources = sources.clone();
        }
        self.last_modified_on = now;
    }
}

/// The built-in ruleset a create's configuration profiles with: the one it named, or
/// [`DEFAULT_EVALUATION_CONFIG_MANAGED_RULESET`] where it named neither a DQDL ruleset nor a
/// built-in one — "used when RulesetName is not set. The default is SIMPLE".
///
/// A create naming its own `RulesetName` gets NO managed ruleset: "specify either RulesetName
/// or ManagedRulesetName, not both", so defaulting one onto a configuration that evaluates
/// with the other would report a ruleset nothing evaluates with.
fn managed_ruleset_of(input: &CreateDataQualityEvaluationConfigInput) -> Option<String> {
    match (&input.ruleset_name, &input.managed_ruleset_name) {
        (_, Some(managed)) => Some(managed.clone()),
        (Some(_), None) => None,
        (None, None) => Some(DEFAULT_EVALUATION_CONFIG_MANAGED_RULESET.to_string()),
    }
}

/// Whether two data sources describe the same tables. The modelled structures derive no
/// equality, so their members are compared here.
pub fn same_evaluation_config_data_source(
    stored: &DataQualityEvaluationConfigDataSource,
    requested: &DataQualityEvaluationConfigDataSource,
) -> bool {
    match (&stored.glue_tables, &requested.glue_tables) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.catalog_id == requested.catalog_id
                && stored.database_name == requested.database_name
                && stored.table_name_pattern == requested.table_name_pattern
                && stored.pre_processing_query == requested.pre_processing_query
                && stored.connection_name == requested.connection_name
                && same_optional_map(
                    stored.additional_options.as_ref(),
                    requested.additional_options.as_ref(),
                )
        }
        _ => false,
    }
}

/// Whether two `AdditionalRunOptions` state the same options, member for member — including
/// the four nested result-writing options, each of which carries the catalog table its
/// results are written to.
pub fn same_evaluation_config_run_options(
    stored: Option<&DataQualityEvaluationConfigAdditionalRunOptions>,
    requested: Option<&DataQualityEvaluationConfigAdditionalRunOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.cloud_watch_metrics_enabled == requested.cloud_watch_metrics_enabled
                && stored.results_s3_prefix == requested.results_s3_prefix
                && stored.composite_rule_evaluation_method
                    == requested.composite_rule_evaluation_method
                && stored.observation_scope == requested.observation_scope
                && stored.observation_mode == requested.observation_mode
                && stored.custom_log_group_prefix == requested.custom_log_group_prefix
                && same_row_level_results(
                    stored.row_level_results.as_ref(),
                    requested.row_level_results.as_ref(),
                )
                && same_profiling_results(
                    stored.profiling_results.as_ref(),
                    requested.profiling_results.as_ref(),
                )
                && same_rule_results(
                    stored.data_quality_rule_results.as_ref(),
                    requested.data_quality_rule_results.as_ref(),
                )
                && same_observation_results(
                    stored.observation_results.as_ref(),
                    requested.observation_results.as_ref(),
                )
        }
        _ => false,
    }
}

/// Whether two row-level result options write the same rows to the same place.
fn same_row_level_results(
    stored: Option<&RowLevelResultsOptions>,
    requested: Option<&RowLevelResultsOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.max_rows_to_write == requested.max_rows_to_write
                && stored.result_type == requested.result_type
                && same_catalog_table_config(
                    stored.catalog_table_config.as_ref(),
                    requested.catalog_table_config.as_ref(),
                )
        }
        _ => false,
    }
}

/// Whether two profiling result options write the same profiles, and the same
/// distributions, to the same places.
fn same_profiling_results(
    stored: Option<&ProfilingResultsOptions>,
    requested: Option<&ProfilingResultsOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.write_profiling_results_enabled == requested.write_profiling_results_enabled
                && same_catalog_table_config(
                    stored.catalog_table_config.as_ref(),
                    requested.catalog_table_config.as_ref(),
                )
                && match (
                    stored.distribution_results.as_ref(),
                    requested.distribution_results.as_ref(),
                ) {
                    (None, None) => true,
                    (Some(stored), Some(requested)) => {
                        stored.write_distribution_results_enabled
                            == requested.write_distribution_results_enabled
                            && same_catalog_table_config(
                                stored.catalog_table_config.as_ref(),
                                requested.catalog_table_config.as_ref(),
                            )
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Whether two rule-result options write the same rule results to the same place.
fn same_rule_results(
    stored: Option<&DataQualityRuleResultsOptions>,
    requested: Option<&DataQualityRuleResultsOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.write_data_quality_rule_results_enabled
                == requested.write_data_quality_rule_results_enabled
                && same_catalog_table_config(
                    stored.catalog_table_config.as_ref(),
                    requested.catalog_table_config.as_ref(),
                )
        }
        _ => false,
    }
}

/// Whether two observation-result options write the same observations to the same place.
fn same_observation_results(
    stored: Option<&ObservationResultsOptions>,
    requested: Option<&ObservationResultsOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.write_observation_results_enabled == requested.write_observation_results_enabled
                && same_catalog_table_config(
                    stored.catalog_table_config.as_ref(),
                    requested.catalog_table_config.as_ref(),
                )
        }
        _ => false,
    }
}

/// Whether two result-table configurations address the same catalog table.
fn same_catalog_table_config(
    stored: Option<&CatalogTableConfigOptions>,
    requested: Option<&CatalogTableConfigOptions>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.database_name == requested.database_name
                && stored.table_name == requested.table_name
                && stored.s3_location == requested.s3_location
                && stored.catalog_id == requested.catalog_id
        }
        _ => false,
    }
}

/// Whether two `AdditionalDataSources` maps name the same sources under the same reference
/// strings.
pub fn same_data_source_map(
    stored: &HashMap<String, DataSource>,
    requested: &HashMap<String, DataSource>,
) -> bool {
    stored.len() == requested.len()
        && stored.iter().all(|(reference, stored)| {
            requested
                .get(reference)
                .is_some_and(|requested| same_data_source(stored, requested))
        })
}

/// Whether two `DataSource` values name the same table, through either member that can carry
/// one.
fn same_data_source(stored: &DataSource, requested: &DataSource) -> bool {
    let same_glue_table = match (&stored.glue_table, &requested.glue_table) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.database_name == requested.database_name
                && stored.table_name == requested.table_name
                && stored.catalog_id == requested.catalog_id
                && stored.connection_name == requested.connection_name
                && same_optional_map(
                    stored.additional_options.as_ref(),
                    requested.additional_options.as_ref(),
                )
        }
        _ => false,
    };
    let same_data_quality_glue_table = match (
        &stored.data_quality_glue_table,
        &requested.data_quality_glue_table,
    ) {
        (None, None) => true,
        (Some(stored), Some(requested)) => {
            stored.database_name == requested.database_name
                && stored.table_name == requested.table_name
                && stored.catalog_id == requested.catalog_id
                && stored.connection_name == requested.connection_name
                && stored.pre_processing_query == requested.pre_processing_query
                && same_optional_map(
                    stored.additional_options.as_ref(),
                    requested.additional_options.as_ref(),
                )
        }
        _ => false,
    };
    same_glue_table && same_data_quality_glue_table
}

/// Whether two optional string maps carry the same pairs, an absent map and an empty one
/// being different things on the wire.
fn same_optional_map(
    stored: Option<&HashMap<String, String>>,
    requested: Option<&HashMap<String, String>>,
) -> bool {
    match (stored, requested) {
        (None, None) => true,
        (Some(stored), Some(requested)) => stored == requested,
        _ => false,
    }
}
