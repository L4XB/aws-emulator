// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served behind the layer that reads its request
//! BODY before the operation does.
//!
//! # Why the door is in front
//!
//! This service refuses a request value in the words of the layer that READ it, and the two
//! halves of a request are read by different layers: the JSON BODY by the validator in front
//! of the handlers ([`super::body_refusal`]), a value on the REQUEST LINE by the service
//! itself ([`super::request_line_refusal`]). `Service::override_refusal` cannot tell those
//! halves apart — it is handed the violations ALONE, and this model binds one member name
//! BOTH ways (`serviceArn` travels in the body of `CreateTest` and as the query parameter of
//! `ListAssertions`, `smithy_query(query="operation",operation="CreateTest,ListAssertions")`),
//! so no rule over violation paths could place them.
//!
//! The door also holds what the body's findings quote: the value the request carried, whole.
//! The framework's own walk renders a long value through a ceiling of its own — a bounded
//! prefix and a marker naming the byte count — and a finding built from that states a length
//! the caller never sent, while the door re-reads the request and restores it.
//!
//! Both are the shared front door (`service_common::front_door`), which re-reads the request
//! through the framework's OWN machinery, so it cannot find a different violation set from
//! the walk behind it; a request it does not refuse is handed to the very operation the
//! generated routing table names, which owns deserialize -> validate -> handle -> serialize
//! and every modelled error.
//!
//! Nothing about the WORDING is here: the body's voice is [`super::body_refusal`]'s and the
//! request line's is [`super::request_line_refusal`]'s, reached through this service's own
//! refusal seam. This module is the wiring, and the one thing it states is that the wiring
//! covers the WHOLE surface — `super::tests::every_modelled_operation_is_served_behind_the_door`
//! holds the list below to the model's own operation set.

use ::service_common::front_door::FrontDoorTable;
use ::smithy_server_runtime::OperationRoutingTable;
use ::std::sync::Arc;

/// Serve one `crate::ops::<module>::<Operation>` per line behind this service's front door,
/// each built from the SHARED engine — so a door and the operation behind it read and write
/// the one store — and keyed by its operation shape name, which is the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! serve_behind_the_door {
    ($door:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $door.serve(crate::ops::$module::$operation::new(Arc::clone($engine)));
        )+
    };
}

/// This service's modelled operations, each served behind its front door.
pub(super) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut door = FrontDoorTable::reporting(super::body_refusal::reported);
    serve_behind_the_door!(
        door,
        engine,
        create_assertion::CreateAssertion,
        create_input_source::CreateInputSource,
        create_policy::CreatePolicy,
        create_report::CreateReport,
        create_service::CreateService,
        create_service_function::CreateServiceFunction,
        create_service_function_resources::CreateServiceFunctionResources,
        create_system::CreateSystem,
        create_test::CreateTest,
        create_test_template::CreateTestTemplate,
        create_test_template_version::CreateTestTemplateVersion,
        create_user_journey::CreateUserJourney,
        delete_assertion::DeleteAssertion,
        delete_input_source::DeleteInputSource,
        delete_policy::DeletePolicy,
        delete_service::DeleteService,
        delete_service_function::DeleteServiceFunction,
        delete_service_function_resources::DeleteServiceFunctionResources,
        delete_system::DeleteSystem,
        delete_test::DeleteTest,
        delete_test_sources::DeleteTestSources,
        delete_test_template::DeleteTestTemplate,
        delete_user_journey::DeleteUserJourney,
        get_dependency_insights::GetDependencyInsights,
        get_failure_mode_finding::GetFailureModeFinding,
        get_policy::GetPolicy,
        get_resilience_score::GetResilienceScore,
        get_scoring_configuration::GetScoringConfiguration,
        get_service::GetService,
        get_system::GetSystem,
        get_test::GetTest,
        get_test_run::GetTestRun,
        get_test_template::GetTestTemplate,
        get_user_journey::GetUserJourney,
        import_app::ImportApp,
        import_policy::ImportPolicy,
        list_assertions::ListAssertions,
        list_dependencies::ListDependencies,
        list_failure_mode_assessments::ListFailureModeAssessments,
        list_failure_mode_findings::ListFailureModeFindings,
        list_input_sources::ListInputSources,
        list_policies::ListPolicies,
        list_policy_events::ListPolicyEvents,
        list_reports::ListReports,
        list_resolved_test_run_target_resources::ListResolvedTestRunTargetResources,
        list_resources::ListResources,
        list_service_events::ListServiceEvents,
        list_service_functions::ListServiceFunctions,
        list_service_score_events::ListServiceScoreEvents,
        list_service_topology_edges::ListServiceTopologyEdges,
        list_services::ListServices,
        list_system_events::ListSystemEvents,
        list_systems::ListSystems,
        list_tags_for_resource::ListTagsForResource,
        list_test_run_dependencies::ListTestRunDependencies,
        list_test_run_events::ListTestRunEvents,
        list_test_run_source_events::ListTestRunSourceEvents,
        list_test_run_sources::ListTestRunSources,
        list_test_runs::ListTestRuns,
        list_test_sources::ListTestSources,
        list_test_template_versions::ListTestTemplateVersions,
        list_test_templates::ListTestTemplates,
        list_tests::ListTests,
        list_user_journeys::ListUserJourneys,
        put_scoring_configuration::PutScoringConfiguration,
        put_test_sources::PutTestSources,
        start_dependency_insights::StartDependencyInsights,
        start_failure_mode_assessment::StartFailureModeAssessment,
        start_test_run::StartTestRun,
        stop_test_run::StopTestRun,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_assertion::UpdateAssertion,
        update_dependency::UpdateDependency,
        update_failure_mode_finding::UpdateFailureModeFinding,
        update_policy::UpdatePolicy,
        update_service::UpdateService,
        update_service_function::UpdateServiceFunction,
        update_system::UpdateSystem,
        update_test::UpdateTest,
        update_test_template::UpdateTestTemplate,
        update_user_journey::UpdateUserJourney,
    );
    door.finish()
}
