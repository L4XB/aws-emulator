// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` this service's boundary DECLARES but cannot APPLY, applied to the
//! request.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused with HTTP 400 before any state this service holds is read or written, in the
//! constraint envelope naming the member and quoting the expression — or, on the surfaces
//! that word their own input validation, in that surface's own sentence
//! ([`super::stated_response`], the one place this service chooses between the two). That
//! holds for every operation carrying such a member, on the read path exactly as on the write
//! path: nothing has to be stored under the name for the check to run, so a malformed name is
//! never answered from a lookup.
//!
//! # Why the boundary does not apply it here
//!
//! The framework's constraint walk compiles each expression with the `regex` crate and treats
//! one it cannot compile as SATISFIED (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here). Nearly every name
//! and id member of this model targets a shape whose expression spells the planes above the
//! Basic Multilingual Plane as a UTF-16 surrogate-PAIR range, and a lone surrogate escape is
//! no scalar value: that engine rejects the expression, so the requirement the model states
//! for those members reaches no request at all, and a value AWS refuses as invalid input
//! instead travels into a handler — where it is answered from a state lookup, under a
//! different error class and naming a different member, or stored as if it were a name like
//! any other.
//!
//! # What this module is
//!
//! The SEAM onto the tree's statement of that rule. Nothing about the model is written down
//! here: WHICH members carry such an expression is read off the operation's own input schema
//! and the CHECK is the model's own expression text, both by
//! [`::service_common::unapplied_patterns`] — this tree's one home for the gap, shared with
//! every other emulated service whose boundary declares an expression it cannot compile, so
//! the check, its step budget and its readings of a model's spelling cannot drift per crate.
//!
//! What is here is the one thing that belongs to this service: WHICH operation a request
//! names ([`judged`], one line per modelled operation, because the framework's type-erased
//! operation surface carries neither the input schema nor the input type), and the decision to
//! state such a clause TOGETHER with the ones the framework's own walk did find, so a request
//! breaking an expression the boundary applies and one it skips is still ONE counted refusal
//! worded by [`super::stated_response`].
//!
//! The positions it reaches are the ones an input SCHEMA can name: a top-level member's own
//! value and the elements of a collection member. A member of a structure the body NESTS is
//! out of that walk's reach and keeps the boundary's own treatment — which is why the handlers
//! that judge such a member themselves ([`super::hash_string_pattern_refusal`]) keep doing so;
//! for a TOP-LEVEL member this layer answers first, with the identical clause.
//!
//! # What it is NOT
//!
//! Not every expression the boundary cannot compile is this layer's to state: the ones this
//! service already decides in a layer of its own stay there — an expression carrying LOOK-AROUND
//! (the catalog's own name, a business-catalog type identifier), and every expression of an
//! operation or a member this service judges itself. [`stated_here`] is that scope, stated in
//! one place.
//!
//! # What it costs
//!
//! A request whose operation declares such an expression is READ here to decide whether this
//! layer refuses it, and read again by the operation that serves it, because the framework
//! hands no already-built input to an operation — the same cost
//! [`super::GlueInputValidation`] pays for the operations it wraps, bounded by the body limits
//! the framework already enforces. A request this layer does not refuse is served exactly as
//! before: nothing is reordered, re-worded or re-rendered for it.

use std::collections::{HashMap, VecDeque};
use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, unapplied_violations,
};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
    Violation, ViolationKind,
};

use super::{ListWalk, ViolationWalk};

/// The walk over ONE operation's input that finds the violations the boundary's own engine
/// declares and does not apply, as a function pointer, so the body below is compiled once for
/// every operation rather than once per operation.
type UnappliedWalk = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// One modelled operation, as everything this layer needs of it: the name a refusal is
/// recorded under, the input schema a clause is stated against, and the three walks over its
/// input.
///
/// Carried as values rather than as a type parameter, so wrapping another operation costs a
/// name, a schema and three function pointers instead of another copy of the body that serves
/// a request.
struct Judged {
    operation: &'static str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    walk: ViolationWalk,
    lists: ListWalk,
    unapplied: UnappliedWalk,
}

/// [`Judged`] for the operation `Op`, read off that operation's own type.
fn judged_of<Op: Operation>() -> Judged {
    Judged {
        operation: Op::NAME,
        input_schema: Op::INPUT_SCHEMA,
        walk: super::refusing_violations_of::<Op>,
        lists: super::submitted_lists_of::<Op>,
        unapplied: unapplied_violations::<Op>,
    }
}

/// Resolve the routing key to the operation it names, one arm per modelled operation.
///
/// The arm's key is the operation shape's own name, because this service's protocol
/// (`smithy_query(query="service_info")`: awsJson1_1) resolves its routing key to that name,
/// which is also the name of the generated operation type.
macro_rules! judged_by_key {
    ($key:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        match $key {
            $(
                stringify!($operation) => {
                    Some(judged_of::<crate::ops::$module::$operation<Eng>>())
                }
            )+
            _ => None,
        }
    };
}

/// The operation the routing key `key` names, or `None` for a key naming none of this
/// service's operations — which leaves the request to the router's own routing failure.
///
/// Listed in full rather than for the operations one recording happens to cover, because the
/// rule above is a property of the MODEL and not of any one operation: a request to any of
/// them carrying a value a member's own expression does not admit is the same refusal. The
/// list sits beside this crate's other full statement of its operation surface
/// (`super::unreadable_values`, which names every operation INPUT for the same reason).
fn judged<Eng: Send + Sync + 'static>(key: &str) -> Option<Judged> {
    judged_by_key!(
        key,
        associate_glossary_terms::AssociateGlossaryTerms,
        batch_create_partition::BatchCreatePartition,
        batch_delete_connection::BatchDeleteConnection,
        batch_delete_partition::BatchDeletePartition,
        batch_delete_table::BatchDeleteTable,
        batch_delete_table_version::BatchDeleteTableVersion,
        batch_get_blueprints::BatchGetBlueprints,
        batch_get_crawlers::BatchGetCrawlers,
        batch_get_custom_entity_types::BatchGetCustomEntityTypes,
        batch_get_data_quality_result::BatchGetDataQualityResult,
        batch_get_data_quality_result_v2::BatchGetDataQualityResultV2,
        batch_get_data_quality_ruleset_evaluation_run::BatchGetDataQualityRulesetEvaluationRun,
        batch_get_dev_endpoints::BatchGetDevEndpoints,
        batch_get_iterable_forms::BatchGetIterableForms,
        batch_get_jobs::BatchGetJobs,
        batch_get_partition::BatchGetPartition,
        batch_get_table_optimizer::BatchGetTableOptimizer,
        batch_get_triggers::BatchGetTriggers,
        batch_get_workflows::BatchGetWorkflows,
        batch_put_data_quality_statistic_annotation::BatchPutDataQualityStatisticAnnotation,
        batch_stop_job_run::BatchStopJobRun,
        batch_update_partition::BatchUpdatePartition,
        cancel_data_quality_rule_recommendation_run::CancelDataQualityRuleRecommendationRun,
        cancel_data_quality_ruleset_evaluation_run::CancelDataQualityRulesetEvaluationRun,
        cancel_ml_task_run::CancelMLTaskRun,
        cancel_statement::CancelStatement,
        check_schema_version_validity::CheckSchemaVersionValidity,
        create_blueprint::CreateBlueprint,
        create_catalog::CreateCatalog,
        create_classifier::CreateClassifier,
        create_column_statistics_task_settings::CreateColumnStatisticsTaskSettings,
        create_connection::CreateConnection,
        create_crawler::CreateCrawler,
        create_custom_entity_type::CreateCustomEntityType,
        create_data_quality_evaluation_config::CreateDataQualityEvaluationConfig,
        create_data_quality_ruleset::CreateDataQualityRuleset,
        create_database::CreateDatabase,
        create_dev_endpoint::CreateDevEndpoint,
        create_glossary::CreateGlossary,
        create_glossary_term::CreateGlossaryTerm,
        create_glue_identity_center_configuration::CreateGlueIdentityCenterConfiguration,
        create_integration::CreateIntegration,
        create_integration_resource_property::CreateIntegrationResourceProperty,
        create_integration_table_properties::CreateIntegrationTableProperties,
        create_job::CreateJob,
        create_ml_transform::CreateMLTransform,
        create_partition::CreatePartition,
        create_partition_index::CreatePartitionIndex,
        create_registry::CreateRegistry,
        create_schema::CreateSchema,
        create_script::CreateScript,
        create_security_configuration::CreateSecurityConfiguration,
        create_session::CreateSession,
        create_table::CreateTable,
        create_table_optimizer::CreateTableOptimizer,
        create_trigger::CreateTrigger,
        create_usage_profile::CreateUsageProfile,
        create_user_defined_function::CreateUserDefinedFunction,
        create_workflow::CreateWorkflow,
        delete_asset::DeleteAsset,
        delete_attachment::DeleteAttachment,
        delete_blueprint::DeleteBlueprint,
        delete_catalog::DeleteCatalog,
        delete_classifier::DeleteClassifier,
        delete_column_statistics_for_partition::DeleteColumnStatisticsForPartition,
        delete_column_statistics_for_table::DeleteColumnStatisticsForTable,
        delete_column_statistics_task_settings::DeleteColumnStatisticsTaskSettings,
        delete_connection::DeleteConnection,
        delete_connection_type::DeleteConnectionType,
        delete_crawler::DeleteCrawler,
        delete_custom_entity_type::DeleteCustomEntityType,
        delete_data_quality_evaluation_config::DeleteDataQualityEvaluationConfig,
        delete_data_quality_ruleset::DeleteDataQualityRuleset,
        delete_database::DeleteDatabase,
        delete_dev_endpoint::DeleteDevEndpoint,
        delete_form_type::DeleteFormType,
        delete_glossary::DeleteGlossary,
        delete_glossary_term::DeleteGlossaryTerm,
        delete_glue_identity_center_configuration::DeleteGlueIdentityCenterConfiguration,
        delete_integration::DeleteIntegration,
        delete_integration_resource_property::DeleteIntegrationResourceProperty,
        delete_integration_table_properties::DeleteIntegrationTableProperties,
        delete_job::DeleteJob,
        delete_ml_transform::DeleteMLTransform,
        delete_partition::DeletePartition,
        delete_partition_index::DeletePartitionIndex,
        delete_registry::DeleteRegistry,
        delete_resource_policy::DeleteResourcePolicy,
        delete_schema::DeleteSchema,
        delete_schema_versions::DeleteSchemaVersions,
        delete_security_configuration::DeleteSecurityConfiguration,
        delete_session::DeleteSession,
        delete_table::DeleteTable,
        delete_table_optimizer::DeleteTableOptimizer,
        delete_table_version::DeleteTableVersion,
        delete_trigger::DeleteTrigger,
        delete_usage_profile::DeleteUsageProfile,
        delete_user_defined_function::DeleteUserDefinedFunction,
        delete_workflow::DeleteWorkflow,
        describe_connection_type::DescribeConnectionType,
        describe_entity::DescribeEntity,
        describe_inbound_integrations::DescribeInboundIntegrations,
        describe_integrations::DescribeIntegrations,
        disassociate_glossary_terms::DisassociateGlossaryTerms,
        get_asset::GetAsset,
        get_asset_type::GetAssetType,
        get_blueprint::GetBlueprint,
        get_blueprint_run::GetBlueprintRun,
        get_blueprint_runs::GetBlueprintRuns,
        get_catalog::GetCatalog,
        get_catalog_discovery::GetCatalogDiscovery,
        get_catalog_import_status::GetCatalogImportStatus,
        get_catalogs::GetCatalogs,
        get_classifier::GetClassifier,
        get_classifiers::GetClassifiers,
        get_column_statistics_for_partition::GetColumnStatisticsForPartition,
        get_column_statistics_for_table::GetColumnStatisticsForTable,
        get_column_statistics_task_run::GetColumnStatisticsTaskRun,
        get_column_statistics_task_runs::GetColumnStatisticsTaskRuns,
        get_column_statistics_task_settings::GetColumnStatisticsTaskSettings,
        get_connection::GetConnection,
        get_connections::GetConnections,
        get_crawler::GetCrawler,
        get_crawler_metrics::GetCrawlerMetrics,
        get_crawlers::GetCrawlers,
        get_custom_entity_type::GetCustomEntityType,
        get_dashboard_url::GetDashboardUrl,
        get_data_catalog_encryption_settings::GetDataCatalogEncryptionSettings,
        get_data_catalog_export_configuration::GetDataCatalogExportConfiguration,
        get_data_quality_evaluation_config::GetDataQualityEvaluationConfig,
        get_data_quality_model::GetDataQualityModel,
        get_data_quality_model_result::GetDataQualityModelResult,
        get_data_quality_result::GetDataQualityResult,
        get_data_quality_result_v2::GetDataQualityResultV2,
        get_data_quality_rule_recommendation_run::GetDataQualityRuleRecommendationRun,
        get_data_quality_ruleset::GetDataQualityRuleset,
        get_data_quality_ruleset_evaluation_run::GetDataQualityRulesetEvaluationRun,
        get_database::GetDatabase,
        get_databases::GetDatabases,
        get_dataflow_graph::GetDataflowGraph,
        get_dev_endpoint::GetDevEndpoint,
        get_dev_endpoints::GetDevEndpoints,
        get_entity_records::GetEntityRecords,
        get_form_type::GetFormType,
        get_glossary::GetGlossary,
        get_glossary_term::GetGlossaryTerm,
        get_glue_identity_center_configuration::GetGlueIdentityCenterConfiguration,
        get_integration_resource_property::GetIntegrationResourceProperty,
        get_integration_table_properties::GetIntegrationTableProperties,
        get_job::GetJob,
        get_job_bookmark::GetJobBookmark,
        get_job_run::GetJobRun,
        get_job_runs::GetJobRuns,
        get_job_upgrade_analysis::GetJobUpgradeAnalysis,
        get_jobs::GetJobs,
        get_lineage_node::GetLineageNode,
        get_mapping::GetMapping,
        get_materialized_view_refresh_task_run::GetMaterializedViewRefreshTaskRun,
        get_ml_task_run::GetMLTaskRun,
        get_ml_task_runs::GetMLTaskRuns,
        get_ml_transform::GetMLTransform,
        get_ml_transforms::GetMLTransforms,
        get_partition::GetPartition,
        get_partition_indexes::GetPartitionIndexes,
        get_partitions::GetPartitions,
        get_plan::GetPlan,
        get_registry::GetRegistry,
        get_resource_policies::GetResourcePolicies,
        get_resource_policy::GetResourcePolicy,
        get_schema::GetSchema,
        get_schema_by_definition::GetSchemaByDefinition,
        get_schema_version::GetSchemaVersion,
        get_schema_versions_diff::GetSchemaVersionsDiff,
        get_security_configuration::GetSecurityConfiguration,
        get_security_configurations::GetSecurityConfigurations,
        get_session::GetSession,
        get_session_endpoint::GetSessionEndpoint,
        get_statement::GetStatement,
        get_system_logs_for_job_run::GetSystemLogsForJobRun,
        get_system_logs_for_session::GetSystemLogsForSession,
        get_system_table::GetSystemTable,
        get_table::GetTable,
        get_table_optimizer::GetTableOptimizer,
        get_table_version::GetTableVersion,
        get_table_versions::GetTableVersions,
        get_tables::GetTables,
        get_tags::GetTags,
        get_trigger::GetTrigger,
        get_triggers::GetTriggers,
        get_unfiltered_partition_metadata::GetUnfilteredPartitionMetadata,
        get_unfiltered_partitions_metadata::GetUnfilteredPartitionsMetadata,
        get_unfiltered_table_metadata::GetUnfilteredTableMetadata,
        get_usage_profile::GetUsageProfile,
        get_user_defined_function::GetUserDefinedFunction,
        get_user_defined_functions::GetUserDefinedFunctions,
        get_workflow::GetWorkflow,
        get_workflow_run::GetWorkflowRun,
        get_workflow_run_properties::GetWorkflowRunProperties,
        get_workflow_runs::GetWorkflowRuns,
        import_catalog_to_glue::ImportCatalogToGlue,
        list_asset_types::ListAssetTypes,
        list_blueprints::ListBlueprints,
        list_column_statistics_task_runs::ListColumnStatisticsTaskRuns,
        list_connection_types::ListConnectionTypes,
        list_crawlers::ListCrawlers,
        list_crawls::ListCrawls,
        list_custom_entity_types::ListCustomEntityTypes,
        list_data_quality_evaluation_configs::ListDataQualityEvaluationConfigs,
        list_data_quality_results::ListDataQualityResults,
        list_data_quality_results_v2::ListDataQualityResultsV2,
        list_data_quality_rule_recommendation_runs::ListDataQualityRuleRecommendationRuns,
        list_data_quality_ruleset_evaluation_runs::ListDataQualityRulesetEvaluationRuns,
        list_data_quality_rulesets::ListDataQualityRulesets,
        list_data_quality_statistic_annotations::ListDataQualityStatisticAnnotations,
        list_data_quality_statistics::ListDataQualityStatistics,
        list_dev_endpoints::ListDevEndpoints,
        list_entities::ListEntities,
        list_form_types::ListFormTypes,
        list_glossaries::ListGlossaries,
        list_glossary_terms::ListGlossaryTerms,
        list_integration_resource_properties::ListIntegrationResourceProperties,
        list_integration_table_properties::ListIntegrationTableProperties,
        list_iterable_forms::ListIterableForms,
        list_jobs::ListJobs,
        list_materialized_view_refresh_task_runs::ListMaterializedViewRefreshTaskRuns,
        list_ml_transforms::ListMLTransforms,
        list_registries::ListRegistries,
        list_schema_versions::ListSchemaVersions,
        list_schemas::ListSchemas,
        list_sessions::ListSessions,
        list_statements::ListStatements,
        list_table_optimizer_runs::ListTableOptimizerRuns,
        list_triggers::ListTriggers,
        list_usage_profiles::ListUsageProfiles,
        list_workflows::ListWorkflows,
        modify_integration::ModifyIntegration,
        post_lineage_event::PostLineageEvent,
        publish_data_quality_result_v2::PublishDataQualityResultV2,
        put_asset::PutAsset,
        put_attachment::PutAttachment,
        put_catalog_discovery::PutCatalogDiscovery,
        put_data_catalog_encryption_settings::PutDataCatalogEncryptionSettings,
        put_data_catalog_export_configuration::PutDataCatalogExportConfiguration,
        put_data_quality_profile_annotation::PutDataQualityProfileAnnotation,
        put_form_type::PutFormType,
        put_resource_policy::PutResourcePolicy,
        put_schema_version_metadata::PutSchemaVersionMetadata,
        put_workflow_run_properties::PutWorkflowRunProperties,
        query_schema_version_metadata::QuerySchemaVersionMetadata,
        register_connection_type::RegisterConnectionType,
        register_schema_version::RegisterSchemaVersion,
        remove_schema_version_metadata::RemoveSchemaVersionMetadata,
        reset_job_bookmark::ResetJobBookmark,
        resume_workflow_run::ResumeWorkflowRun,
        run_statement::RunStatement,
        search_assets::SearchAssets,
        search_tables::SearchTables,
        start_blueprint_run::StartBlueprintRun,
        start_column_statistics_task_run::StartColumnStatisticsTaskRun,
        start_column_statistics_task_run_schedule::StartColumnStatisticsTaskRunSchedule,
        start_crawler::StartCrawler,
        start_crawler_schedule::StartCrawlerSchedule,
        start_data_quality_rule_recommendation_run::StartDataQualityRuleRecommendationRun,
        start_data_quality_ruleset_evaluation_run::StartDataQualityRulesetEvaluationRun,
        start_export_labels_task_run::StartExportLabelsTaskRun,
        start_import_labels_task_run::StartImportLabelsTaskRun,
        start_job_run::StartJobRun,
        start_job_upgrade_analysis::StartJobUpgradeAnalysis,
        start_materialized_view_refresh_task_run::StartMaterializedViewRefreshTaskRun,
        start_ml_evaluation_task_run::StartMLEvaluationTaskRun,
        start_ml_labeling_set_generation_task_run::StartMLLabelingSetGenerationTaskRun,
        start_trigger::StartTrigger,
        start_workflow_run::StartWorkflowRun,
        stop_column_statistics_task_run::StopColumnStatisticsTaskRun,
        stop_column_statistics_task_run_schedule::StopColumnStatisticsTaskRunSchedule,
        stop_crawler::StopCrawler,
        stop_crawler_schedule::StopCrawlerSchedule,
        stop_job_upgrade_analysis::StopJobUpgradeAnalysis,
        stop_materialized_view_refresh_task_run::StopMaterializedViewRefreshTaskRun,
        stop_session::StopSession,
        stop_trigger::StopTrigger,
        stop_workflow_run::StopWorkflowRun,
        tag_resource::TagResource,
        test_connection::TestConnection,
        untag_resource::UntagResource,
        update_asset::UpdateAsset,
        update_blueprint::UpdateBlueprint,
        update_catalog::UpdateCatalog,
        update_classifier::UpdateClassifier,
        update_column_statistics_for_partition::UpdateColumnStatisticsForPartition,
        update_column_statistics_for_table::UpdateColumnStatisticsForTable,
        update_column_statistics_task_settings::UpdateColumnStatisticsTaskSettings,
        update_connection::UpdateConnection,
        update_crawler::UpdateCrawler,
        update_crawler_schedule::UpdateCrawlerSchedule,
        update_data_quality_evaluation_config::UpdateDataQualityEvaluationConfig,
        update_data_quality_ruleset::UpdateDataQualityRuleset,
        update_database::UpdateDatabase,
        update_dev_endpoint::UpdateDevEndpoint,
        update_glossary::UpdateGlossary,
        update_glossary_term::UpdateGlossaryTerm,
        update_glue_identity_center_configuration::UpdateGlueIdentityCenterConfiguration,
        update_integration_resource_property::UpdateIntegrationResourceProperty,
        update_integration_table_properties::UpdateIntegrationTableProperties,
        update_job::UpdateJob,
        update_job_from_source_control::UpdateJobFromSourceControl,
        update_ml_transform::UpdateMLTransform,
        update_partition::UpdatePartition,
        update_registry::UpdateRegistry,
        update_schema::UpdateSchema,
        update_source_control_from_job::UpdateSourceControlFromJob,
        update_system_table::UpdateSystemTable,
        update_table::UpdateTable,
        update_table_optimizer::UpdateTableOptimizer,
        update_trigger::UpdateTrigger,
        update_usage_profile::UpdateUsageProfile,
        update_user_defined_function::UpdateUserDefinedFunction,
        update_workflow::UpdateWorkflow,
    )
}

/// Whether this layer refuses `req`: a value of it is outside an expression the operation
/// `key` names declares and the boundary validator does not apply.
///
/// `false` for every other request, including one that breaks a constraint the boundary DOES
/// apply, which the layers behind this one answer exactly as they did before.
pub(super) fn refuses<Eng: Send + Sync + 'static>(
    key: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> bool {
    judged::<Eng>(key).is_some_and(|judged| !stated_here(&judged, protocol, req).is_empty())
}

/// The UTF-16 spelling of the planes above the Basic Multilingual Plane — a HIGH surrogate
/// followed by a LOW one, as the range `U+10000`..`U+10FFFF` — which this model's printable-range
/// expressions write their last range as.
///
/// Reference data about the EXPRESSIONS, not about any member: a lone surrogate escape is no
/// scalar value, so an expression carrying this text is one the boundary's engine rejects for
/// the way it is SPELLED rather than for anything it requires, which is the class this layer
/// applies.
const SURROGATE_PAIR_RANGE: &str = r"\uD800\uDC00-\uDBFF\uDFFF";

/// The clauses this layer states for `req`: the violations of the expressions it applies.
///
/// Three classes of expression the boundary cannot compile are NOT this layer's, and each is
/// decided by a layer of this service that already states a refusal of its own for it:
///
/// * an expression the boundary cannot compile for a CAPABILITY reason — the look-around a
///   catalog's own `Name` and a business-catalog type's identifier declare — belongs to a
///   member one of those surfaces judges itself: the catalog operations state a segment of a
///   catalog path at the catalog's own `name` or in the catalog surface's own sentence
///   (`crate::state::messages`), and the business-catalog surface RESOLVES a type identifier,
///   so a name no type is registered under is a miss there rather than a malformed request.
///   So only an expression spelling the printable range ([`SURROGATE_PAIR_RANGE`]) is stated
///   here;
/// * every expression of an operation that judges its own members
///   ([`JUDGED_BY_THE_OPERATION`]), whose refusal that operation words itself;
/// * the expression of a member whose own GRAMMAR this service states
///   ([`JUDGED_BY_ITS_GRAMMAR`]), which is narrower than the expression — so a value outside
///   the expression is outside that grammar too, and the grammar's sentence is the refusal.
fn stated_here(
    judged: &Judged,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    if JUDGED_BY_THE_OPERATION.contains(&judged.operation) {
        return Vec::new();
    }
    let mut stated = (judged.unapplied)(protocol, req);
    stated.retain(|violation| match &violation.kind {
        ViolationKind::Pattern(expression) => {
            expression.contains(SURROGATE_PAIR_RANGE)
                && !JUDGED_BY_ITS_GRAMMAR.contains(&super::named_member(&violation.path))
        }
        // The walk states nothing else; a violation of another class is the boundary's own.
        _ => false,
    });
    stated
}

/// The members whose own GRAMMAR this service states, wherever they are carried: the member a
/// request names the Data Catalog it addresses by, which every operation that resolves one
/// holds to the spelling the service publishes for an id — the account-id prefix and the
/// character set its sentence names (`crate::state::invalid_data_catalog_id`).
///
/// That grammar admits strictly less than the member's own expression, so a value outside the
/// expression is outside the grammar as well and the refusal is the grammar's own sentence;
/// stating the expression clause here would answer the narrower check's request with the wider
/// check's words.
const JUDGED_BY_ITS_GRAMMAR: [&str; 1] = ["catalogId"];

/// The operations that judge the expressions of their own members, in their own handler,
/// because both halves of such a refusal are that surface's own: the ERROR it travels in (the
/// operation's modelled `InvalidInputException` rather than the constraint validator's
/// envelope, as `super::CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS` records for its own set) and
/// the member path a clause about one ELEMENT of a collection names (the element itself,
/// where the shared renderer groups such a clause at the collection member).
///
/// RECORDED per operation, exactly as that set is: which of the two layers in front of this
/// service answers a constraint violation is a property of the SURFACE, so it cannot be read
/// off the model. This layer is therefore read only where nothing else states the refusal.
const JUDGED_BY_THE_OPERATION: [&str; 11] = [
    "BatchGetDataQualityResult",
    "BatchGetDataQualityResultV2",
    "BatchGetDataQualityRulesetEvaluationRun",
    "CancelDataQualityRuleRecommendationRun",
    "CancelDataQualityRulesetEvaluationRun",
    "GetColumnStatisticsTaskRun",
    "GetDataQualityResult",
    "GetDataQualityResultV2",
    "GetDataQualityRuleRecommendationRun",
    "GetDataQualityRulesetEvaluationRun",
    "GetSecurityConfiguration",
];

/// Serves the request [`refuses`] claimed: the refusal this service words for the clauses the
/// boundary validator will not state.
///
/// Zero-sized — it holds no engine and no operation instance. The engine TYPE is all it
/// carries, because that is what names the generated operation types the walks above are read
/// off; a request it finds nothing to state about is handed to the generated operation in the
/// routing table, which remains the only thing that serves one.
pub(super) struct DeclaredPatterns<Eng> {
    service: PhantomData<fn() -> Eng>,
}

impl<Eng> DeclaredPatterns<Eng> {
    /// The one instance this service holds.
    pub(super) const fn new() -> Self {
        Self {
            service: PhantomData,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for DeclaredPatterns<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            // The protocol is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                protocol
                    .routing_key(req)
                    .ok()
                    .and_then(judged::<Eng>)
                    .and_then(|judged| refusal_of(&judged, protocol, req))
            };
            if let Some((operation, response)) = refused {
                // The row the framework sequence would have recorded for this request, so a
                // refused one is not a hole in the telemetry series.
                super::record_input_refusal(operation, ctx, started.elapsed());
                return response;
            }
            // Nothing to state: the request is served by the generated operation, which runs
            // the whole framework sequence (deserialize, validate, handle, serialize) plus
            // its telemetry over the same bytes. Reached through the routing table rather
            // than through `override_operation`, which would route straight back here.
            match svc
                .definition()
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| svc.definition().routing_table().get(key))
            {
                Some(served) => served.run(svc, req, ctx).await,
                // Unreachable in practice: this layer is only reached for a request whose
                // routing key names a modelled operation. Answer the framework's own
                // no-such-operation response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names (the generated table's instance), which is what the model bakes them
    /// on, so answering a refusal here cannot change which schemes sign a request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// The response refusing `req` for the operation `judged`, or `None` when there is nothing to
/// state — which leaves the request to that operation.
///
/// The clauses the boundary's own engine could not apply ([`unapplied_violations`]) are stated
/// TOGETHER with the ones the framework's walk did find, in the order one refusal states its
/// clauses ([`stated_together_keeping_clause_order`], which places each clause where its
/// member is declared and leaves the clauses about one member as the walk collected them), and
/// the refusal is worded by the one place this service words a pre-handler refusal
/// ([`super::stated_response`]). So a request breaking an expression the boundary applies and
/// one it skips is ONE counted refusal, and a clause this layer adds reads exactly like one
/// the boundary states for an expression it does compile.
fn refusal_of(
    judged: &Judged,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(&'static str, RtResponse)> {
    let unapplied = stated_here(judged, protocol, req);
    if unapplied.is_empty() {
        return None;
    }
    let walked = (judged.walk)(protocol, req);
    let echoed = stated_with_echoes(judged.input_schema, walked, unapplied);
    // The LISTS the request carried, which no violation holds: a constraint one of a list's
    // elements broke is stated at the list member quoting the whole list, and only this side
    // of the walk can read it back.
    let submitted_lists = (judged.lists)(protocol, req);
    let positions = |member: &str| super::carried_positions(member, &submitted_lists, &echoed);
    let stated_lists = super::stated_collections(judged.operation, &submitted_lists, &positions);
    let quoted_collection = |collection: &str| stated_lists.get(collection).cloned();
    let response = super::stated_response(
        judged.operation,
        judged.input_schema,
        protocol,
        &echoed,
        &quoted_collection,
        &positions,
    )?;
    Some((judged.operation, response))
}

/// The two violation sets stated as one, each clause keeping the ECHO the collecting walk
/// paired it with.
///
/// The ECHO is what restores the collection a clause stated at a collection member quotes,
/// where the walk stored its own `<n> items` summary of one; a clause this layer adds is about
/// a scalar leaf and already carries that leaf's own value, so it is stated with no collection
/// to restore ([`SubmittedEcho::Unrendered`]).
///
/// Each stated clause takes an echo from its own queue and takes it OUT of the pool, so two
/// identical clauses cannot share one echo and pairing stays linear in the clauses rather than
/// square.
fn stated_with_echoes(
    input_schema: &'static ::aws_smithy_schema::Schema,
    walked: Vec<(Violation, SubmittedEcho)>,
    unapplied: Vec<Violation>,
) -> Vec<(Violation, SubmittedEcho)> {
    let mut pool: HashMap<EchoKey, VecDeque<SubmittedEcho>> = HashMap::new();
    for (violation, echo) in &walked {
        pool.entry(echo_key(violation))
            .or_default()
            .push_back(echo.clone());
    }
    let stated = stated_together_keeping_clause_order(
        input_schema,
        walked.into_iter().map(|(violation, _)| violation).collect(),
        unapplied,
    );
    stated
        .into_iter()
        .map(|violation| {
            let echo = pool
                .get_mut(&echo_key(&violation))
                .and_then(VecDeque::pop_front)
                .unwrap_or(SubmittedEcho::Unrendered);
            (violation, echo)
        })
        .collect()
}

/// What two violations are the SAME violation by, for the pairing above: the member the clause
/// names and the clause itself, which carries the requirement and the value.
///
/// A key rather than the violation itself because the framework's `Violation` is comparable but
/// not hashable, and this stands for exactly the equality the echo is looked up by.
type EchoKey = (String, String);

/// [`EchoKey`] of one violation.
fn echo_key(violation: &Violation) -> EchoKey {
    (violation.path.clone(), violation.message())
}
