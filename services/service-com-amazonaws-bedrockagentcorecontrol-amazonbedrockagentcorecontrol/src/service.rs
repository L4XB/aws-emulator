// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. This service DOES use it, not to re-route but to serve each
//!   modelled operation wrapped in [`StatedPerOperation`]; see below.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. It states one through [`validation`], the same module
//!   [`StatedPerOperation`] states one through.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## This service's edited seam: how a broken constraint is stated
//!
//! [`validation`] owns the sentence (its module docs state the rules); this file owns the
//! seam that feeds it. Three parts of that sentence the framework cannot produce on its
//! own, because [`Service::override_refusal`] is handed the violations ALONE — no
//! operation, no request:
//!
//! * WHICH BACKEND answered. This endpoint fronts several AgentCore services, one per
//!   resource family, and the recorded refusals of the families listed in
//!   [`validation::VALUE_LESS_FAMILIES`] quote no value while every other
//!   family quotes the one the request carried — for violations that are otherwise
//!   identical (the same member path, the same `@pattern`). The family is a property of the
//!   OPERATION, read off the `@http` URI its input schema declares.
//! * the ELEMENT CONSTRAINT SET a clause states at a collection member, which is read off
//!   that operation's input schema rather than off the refusal (a refusal carries only the
//!   constraints that failed).
//! * the VALUE a clause echoes: the framework's walk stores it ELIDED (a 256-byte prefix
//!   plus `... [<n> bytes]`, a marker AWS never emits), and the value a clause states at a
//!   LIST member is the whole list, which no violation carries.
//!
//! [`StatedPerOperation`] is where all three come from: every modelled operation is served
//! wrapped in it, the wrapper asks `service_common::validation` for the framework's OWN
//! violations against that operation's input schema — echoes restored — together with the
//! request's own lists, and [`validation`] turns them into the sentence. `override_refusal`
//! words a refusal that reaches the centralized walk anyway through that same module, so
//! the wording lives in ONE place.
//!
//! ## This service's other edited seam: the refusal that PRECEDES validation
//!
//! A signed call is decided by IAM ahead of the service, so a principal whose policies do
//! not allow the action is refused before the model's constraints are checked — earlier than
//! any handler runs, and earlier than the centralized walk's own refusal.
//! [`StatedPerOperation`] is therefore where that decision is taken too, ahead of the
//! wording above: [`authorization`] states the rule and words the refusal. The account's
//! ENTITLEMENT to the feature a request addresses is decided in the same place and for the
//! same reason — it is a fact about the account rather than about the request, so it precedes
//! every statement about the request: [`entitlement`] states that rule.
//!
//! ## This service's other edited seam: the endpoint a gateway publishes
//!
//! A gateway's `gatewayUrl` is a host of its OWN
//! (`<gatewayId>.gateway.bedrock-agentcore.<region>.amazonaws.com`), not this service's
//! control-plane endpoint, and what a client drives on it is the Model Context Protocol
//! rather than a modelled operation. `can_handle` therefore also claims that host — no
//! routing key can name it, so without the claim the router answers `404 UnknownService`
//! for a URL this service handed out — and `override_operation` names [`mcp`]'s surface
//! for it, so the emulator verifies the credential the request carries before anything is
//! served. It claims, for the same reason, the path of one of a gateway's TARGETS at this
//! emulator's own endpoint, which is the address a client composing that path onto the
//! origin of the published URL builds ([`mcp::gateway_publishing_target_path`]). [`mcp`]
//! documents what answers there.
//!
//! ## This service's other edited seam: the page a consent portal publishes
//!
//! A consent portal reports `portalUrl` for an end user to open, and this emulator
//! publishes that address on its OWN endpoint ([`crate::state::consent_portal_url`]) because
//! AWS serves its portals on a host this emulator neither owns nor answers on. `can_handle`
//! therefore also claims a fetch of exactly that path and `override_routing_error` answers
//! it with the stored portal's page, unauthenticated and as a web page rather than a modelled
//! API envelope — which is how that address is opened. [`consent_portal`] documents what
//! answers there.
//!
//! ## This service's other edited seam: the address a payment connector publishes
//!
//! A `QUICK_CREATE` payment connector reports `authorizationUrl` for an end user to open,
//! published on this emulator's OWN endpoint for the same reason a portal's page is
//! ([`crate::state::payment_connector_authorization_url`]). `can_handle` claims a fetch of
//! exactly that path and `override_routing_error` answers it with the stored connector's
//! page. [`payment_connector_authorization`] documents what answers there.
//!
//! ## This service's other edited seam: the file a dataset read announces
//!
//! `GetDataset` reports `downloadUrl` for a client to fetch the resolved version's
//! consolidated file from, published on this emulator's OWN endpoint because AWS serves it
//! from Amazon S3 ([`crate::state::dataset_download_path`]). `can_handle` claims a fetch of
//! that path and `override_operation` names [`dataset_download`]'s plane for it, so the
//! emulator verifies the signature the announced URL carries before the file is served.

//! ## This service's other edited seam: the idempotency token a repeat carries
//!
//! Every mutating operation binds `clientToken`, and a repeat of one token with DIFFERENT
//! parameters is refused rather than applied — a judgement about the REQUEST, which the
//! handler never sees as sent, so it is taken here for every operation at once.
//! [`client_token`] states that rule.

pub mod authorization;
pub(crate) mod client_token;
pub mod consent_portal;
pub(crate) mod dataset_collection_reads;
pub(crate) mod dataset_download;
pub mod dependent_grants;
pub mod entitlement;
pub(crate) mod evaluator_metadata_projection;
pub(crate) mod gateway_refusal;
pub mod mcp;
pub mod payment_connector_authorization;
pub(crate) mod served_page;
pub(crate) mod validation;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::SubmittedEcho;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    OperationRoutingTable, Refusal, Refused, ServerHttpProtocol, Service, Violation,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The host-style endpoint this service is addressed by:
/// `bedrock-agentcore-control.<region>.amazonaws.com`.
///
/// Source: `smithy_query(query="service_info", model_path="services/\
/// service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/\
/// smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`
/// — `awsService.endpointPrefix` is `bedrock-agentcore-control`, while `sigv4Name` is the
/// shorter `bedrock-agentcore`. The two differ, so the endpoint name is NOT derivable
/// from the generated identity and is stated here.
const ENDPOINT_PREFIX: &str = "bedrock-agentcore-control";

/// The `com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The model-derived half of this service, with the ONE refusal a gateway's own data
    /// plane words itself stated in that gateway's words rather than the authentication
    /// layer's ([`gateway_refusal`]). Every other question — identity, the protocol, the
    /// routing table, every other rendering — is answered by the generated definition it
    /// wraps.
    entry: gateway_refusal::GatewayEndpointRefusals<Eng>,
    /// The SAME shared engine the entry constructed every operation from, kept so
    /// the pre-authorization seam below can read this service's store. A routing
    /// decision that depends on stored state has no handler to read it in.
    engine: Arc<Eng>,
    /// The denial that seam serves, built once (it holds nothing per-request)
    /// because `override_operation` hands back a borrow of `&self`.
    denial: CapacityProviderDenial,
    /// Serves the MCP wire surface a gateway publishes — the endpoint `CreateGateway`
    /// hands back in `gatewayUrl`. Held on the service because
    /// [`Service::override_operation`] hands the router a BORROW of one of its own
    /// operations, and it owns the shared engine so every answer is computed from the
    /// same store the control-plane handlers write.
    gateway_mcp: mcp::GatewayMcpSurface<Eng>,
    /// Serves a COLLECTION READ of a dataset listing with the listing operation itself,
    /// held here for the same reason the denial above is: this seam hands the router a
    /// borrow of one of the service's own operations. It holds nothing per request.
    dataset_collection_read: dataset_collection_reads::CollectionRead,
    /// Serves the CONSOLIDATED FILE of one dataset version, at the presigned address
    /// `GetDataset` announces in `downloadUrl`. Held on the service for the same reason
    /// the surfaces above are, and it owns the shared engine so the file a fetch yields
    /// is computed from the store the dataset handlers write.
    dataset_download: dataset_download::DatasetDownloadPlane<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`StatedPerOperation`] so a refused request is worded the way the backend serving
    /// that operation words it. Keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store.
    stated: OperationRoutingTable,
}

/// Answers one request with this service's modelled permissions refusal: HTTP 403
/// `AccessDeniedException`, in the service's OWN protocol envelope.
///
/// An [`ErasedOperation`] rather than a modelled `Operation` because it answers a
/// request the framework's centralized walk would refuse FIRST: that walk validates
/// the model's input constraints before any handler runs, and this refusal is an
/// authorization decision, which AWS takes before it validates. The envelope is not
/// hand-rolled: it is rendered by the service's own model-derived renderer
/// (`ErasedServiceDefinition::framework_error_response`), the same one every
/// framework-level refusal of this service goes through, so the code, the status and
/// the `x-amzn-errortype` header are the protocol's and not this file's.
///
/// The WORDS are the service's, stated once in
/// [`crate::state::CAPACITY_PROVIDER_DENIAL`] and shared with the handler, so the seam
/// and the operation cannot tell a caller two different things.
struct CapacityProviderDenial;

impl ErasedOperation for CapacityProviderDenial {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let _ = ctx;
        Box::pin(async move {
            svc.definition().framework_error_response(
                ProtocolError::Unauthenticated {
                    code: crate::state::ACCESS_DENIED_SHAPE,
                    message: crate::state::CAPACITY_PROVIDER_DENIAL,
                },
                req,
            )
        })
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by its operation shape name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(StatedPerOperation::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                    ::std::sync::Arc::clone(&$engine),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut stated = OperationRoutingTable::new();
        // EVERY modelled operation (171 of them, one per file in `src/ops/`), because the
        // wording rule is the SERVICE's and not one operation's: which family an operation
        // belongs to, and what its collections' elements must satisfy, are read off that
        // operation's own input schema, so one code path words every refusal. An operation
        // whose input declares no constraint simply never has a violation to state, and a
        // still-scaffolded one is wrapped too — the framework refuses a bad request before
        // any handler runs, so its refusals are this service's words even while its success
        // path is a 501. An operation added later is added here as well, or it answers a
        // refusal in the framework's wording rather than this service's;
        // `tests::every_modelled_operation_is_served_with_this_services_refusal_wording`
        // fails when one is missing.
        wrap_operations!(
            stated,
            engine,
            add_dataset_examples::AddDatasetExamples,
            batch_put_gateway_rate_limits::BatchPutGatewayRateLimits,
            create_agent_runtime::CreateAgentRuntime,
            create_agent_runtime_endpoint::CreateAgentRuntimeEndpoint,
            create_api_key_credential_provider::CreateApiKeyCredentialProvider,
            create_browser::CreateBrowser,
            create_browser_profile::CreateBrowserProfile,
            create_capacity_provider::CreateCapacityProvider,
            create_code_interpreter::CreateCodeInterpreter,
            create_configuration_bundle::CreateConfigurationBundle,
            create_consent_portal::CreateConsentPortal,
            create_dataset::CreateDataset,
            create_dataset_version::CreateDatasetVersion,
            create_evaluator::CreateEvaluator,
            create_gateway::CreateGateway,
            create_gateway_rate_limit::CreateGatewayRateLimit,
            create_gateway_rule::CreateGatewayRule,
            create_gateway_target::CreateGatewayTarget,
            create_harness::CreateHarness,
            create_harness_endpoint::CreateHarnessEndpoint,
            create_memory::CreateMemory,
            create_oauth2_credential_provider::CreateOauth2CredentialProvider,
            create_online_evaluation_config::CreateOnlineEvaluationConfig,
            create_payment_connector::CreatePaymentConnector,
            create_payment_credential_provider::CreatePaymentCredentialProvider,
            create_payment_manager::CreatePaymentManager,
            create_policy::CreatePolicy,
            create_policy_engine::CreatePolicyEngine,
            create_registry::CreateRegistry,
            create_registry_record::CreateRegistryRecord,
            create_workload_identity::CreateWorkloadIdentity,
            delete_agent_runtime::DeleteAgentRuntime,
            delete_agent_runtime_endpoint::DeleteAgentRuntimeEndpoint,
            delete_api_key_credential_provider::DeleteApiKeyCredentialProvider,
            delete_browser::DeleteBrowser,
            delete_browser_profile::DeleteBrowserProfile,
            delete_capacity_provider::DeleteCapacityProvider,
            delete_code_interpreter::DeleteCodeInterpreter,
            delete_configuration_bundle::DeleteConfigurationBundle,
            delete_consent_portal::DeleteConsentPortal,
            delete_dataset::DeleteDataset,
            delete_dataset_examples::DeleteDatasetExamples,
            delete_evaluator::DeleteEvaluator,
            delete_gateway::DeleteGateway,
            delete_gateway_rate_limit::DeleteGatewayRateLimit,
            delete_gateway_rule::DeleteGatewayRule,
            delete_gateway_target::DeleteGatewayTarget,
            delete_harness::DeleteHarness,
            delete_harness_endpoint::DeleteHarnessEndpoint,
            delete_memory::DeleteMemory,
            delete_oauth2_credential_provider::DeleteOauth2CredentialProvider,
            delete_online_evaluation_config::DeleteOnlineEvaluationConfig,
            delete_payment_connector::DeletePaymentConnector,
            delete_payment_credential_provider::DeletePaymentCredentialProvider,
            delete_payment_manager::DeletePaymentManager,
            delete_policy::DeletePolicy,
            delete_policy_engine::DeletePolicyEngine,
            delete_registry::DeleteRegistry,
            delete_registry_record::DeleteRegistryRecord,
            delete_resource_policy::DeleteResourcePolicy,
            delete_workload_identity::DeleteWorkloadIdentity,
            get_agent_insight_store::GetAgentInsightStore,
            get_agent_runtime::GetAgentRuntime,
            get_agent_runtime_endpoint::GetAgentRuntimeEndpoint,
            get_api_key_credential_provider::GetApiKeyCredentialProvider,
            get_browser::GetBrowser,
            get_browser_profile::GetBrowserProfile,
            get_capacity_provider::GetCapacityProvider,
            get_code_interpreter::GetCodeInterpreter,
            get_configuration_bundle::GetConfigurationBundle,
            get_configuration_bundle_version::GetConfigurationBundleVersion,
            get_consent_portal::GetConsentPortal,
            get_dataset::GetDataset,
            get_evaluator::GetEvaluator,
            get_gateway::GetGateway,
            get_gateway_rate_limit::GetGatewayRateLimit,
            get_gateway_rule::GetGatewayRule,
            get_gateway_target::GetGatewayTarget,
            get_harness::GetHarness,
            get_harness_endpoint::GetHarnessEndpoint,
            get_memory::GetMemory,
            get_oauth2_credential_provider::GetOauth2CredentialProvider,
            get_online_evaluation_config::GetOnlineEvaluationConfig,
            get_payment_connector::GetPaymentConnector,
            get_payment_credential_provider::GetPaymentCredentialProvider,
            get_payment_manager::GetPaymentManager,
            get_policy::GetPolicy,
            get_policy_engine::GetPolicyEngine,
            get_policy_engine_summary::GetPolicyEngineSummary,
            get_policy_generation::GetPolicyGeneration,
            get_policy_generation_summary::GetPolicyGenerationSummary,
            get_policy_summary::GetPolicySummary,
            get_registry::GetRegistry,
            get_registry_record::GetRegistryRecord,
            get_resource_policy::GetResourcePolicy,
            get_token_vault::GetTokenVault,
            get_workload_identity::GetWorkloadIdentity,
            list_agent_insight_stores::ListAgentInsightStores,
            list_agent_runtime_endpoints::ListAgentRuntimeEndpoints,
            list_agent_runtime_versions::ListAgentRuntimeVersions,
            list_agent_runtime_versions_by_capacity_provider::ListAgentRuntimeVersionsByCapacityProvider,
            list_agent_runtimes::ListAgentRuntimes,
            list_api_key_credential_providers::ListApiKeyCredentialProviders,
            list_browser_profiles::ListBrowserProfiles,
            list_browsers::ListBrowsers,
            list_capacity_providers::ListCapacityProviders,
            list_code_interpreters::ListCodeInterpreters,
            list_configuration_bundle_versions::ListConfigurationBundleVersions,
            list_configuration_bundles::ListConfigurationBundles,
            list_consent_portals::ListConsentPortals,
            list_dataset_examples::ListDatasetExamples,
            list_dataset_versions::ListDatasetVersions,
            list_datasets::ListDatasets,
            list_evaluators::ListEvaluators,
            list_gateway_rate_limits::ListGatewayRateLimits,
            list_gateway_rules::ListGatewayRules,
            list_gateway_targets::ListGatewayTargets,
            list_gateways::ListGateways,
            list_harness_endpoints::ListHarnessEndpoints,
            list_harness_versions::ListHarnessVersions,
            list_harnesses::ListHarnesses,
            list_memories::ListMemories,
            list_oauth2_credential_providers::ListOauth2CredentialProviders,
            list_online_evaluation_configs::ListOnlineEvaluationConfigs,
            list_payment_connectors::ListPaymentConnectors,
            list_payment_credential_providers::ListPaymentCredentialProviders,
            list_payment_managers::ListPaymentManagers,
            list_policies::ListPolicies,
            list_policy_engine_summaries::ListPolicyEngineSummaries,
            list_policy_engines::ListPolicyEngines,
            list_policy_generation_assets::ListPolicyGenerationAssets,
            list_policy_generation_summaries::ListPolicyGenerationSummaries,
            list_policy_generations::ListPolicyGenerations,
            list_policy_summaries::ListPolicySummaries,
            list_registries::ListRegistries,
            list_registry_records::ListRegistryRecords,
            list_tags_for_resource::ListTagsForResource,
            list_workload_identities::ListWorkloadIdentities,
            put_resource_policy::PutResourcePolicy,
            reset_token_vault_key_material::ResetTokenVaultKeyMaterial,
            rotate_payment_connector_credentials::RotatePaymentConnectorCredentials,
            set_token_vault_cmk::SetTokenVaultCMK,
            start_policy_generation::StartPolicyGeneration,
            submit_registry_record_for_approval::SubmitRegistryRecordForApproval,
            synchronize_gateway_targets::SynchronizeGatewayTargets,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_agent_insight_store::UpdateAgentInsightStore,
            update_agent_runtime::UpdateAgentRuntime,
            update_agent_runtime_endpoint::UpdateAgentRuntimeEndpoint,
            update_api_key_credential_provider::UpdateApiKeyCredentialProvider,
            update_capacity_provider::UpdateCapacityProvider,
            update_configuration_bundle::UpdateConfigurationBundle,
            update_consent_portal::UpdateConsentPortal,
            update_dataset::UpdateDataset,
            update_dataset_examples::UpdateDatasetExamples,
            update_evaluator::UpdateEvaluator,
            update_gateway::UpdateGateway,
            update_gateway_rate_limit::UpdateGatewayRateLimit,
            update_gateway_rule::UpdateGatewayRule,
            update_gateway_target::UpdateGatewayTarget,
            update_harness::UpdateHarness,
            update_harness_endpoint::UpdateHarnessEndpoint,
            update_memory::UpdateMemory,
            update_oauth2_credential_provider::UpdateOauth2CredentialProvider,
            update_online_evaluation_config::UpdateOnlineEvaluationConfig,
            update_payment_connector::UpdatePaymentConnector,
            update_payment_credential_provider::UpdatePaymentCredentialProvider,
            update_payment_manager::UpdatePaymentManager,
            update_policy::UpdatePolicy,
            update_policy_engine::UpdatePolicyEngine,
            update_registry::UpdateRegistry,
            update_registry_record::UpdateRegistryRecord,
            update_registry_record_status::UpdateRegistryRecordStatus,
            update_workload_identity::UpdateWorkloadIdentity,
        );
        Self {
            gateway_mcp: mcp::GatewayMcpSurface::new(Arc::clone(&engine)),
            dataset_download: dataset_download::DatasetDownloadPlane::new(Arc::clone(&engine)),
            entry: gateway_refusal::GatewayEndpointRefusals::new(Arc::clone(&engine)),
            engine,
            denial: CapacityProviderDenial,
            dataset_collection_read: dataset_collection_reads::CollectionRead,
            stated,
        }
    }
}

/// One modelled operation, served so that a request refused before its handler runs is
/// answered the way the backend serving that operation answers it: the authorization
/// decision the calling principal's policies settle, and otherwise the family's value
/// policy, the element constraint sets its own input schema declares, and the value as
/// submitted.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`pre_handler`]), so this cannot refuse a request the framework's own
/// walk would accept, nor accept one it would refuse. The cost is that a request this
/// wrapper does not refuse is read twice, once here and once in the operation's own
/// sequence, because the framework hands no already-built input to an operation. The
/// structurally right place for the collecting half is the frozen crate — handing a
/// handler, or `override_refusal`, the input it already built — which
/// `services/common/src/validation.rs` records as the core seam this re-read exists only
/// until.
struct StatedPerOperation<O, Eng> {
    operation: O,
    /// The SAME shared engine the operation was constructed from, so the authorization
    /// decision this wrapper takes AHEAD of the framework's validation can read the
    /// principal's policies out of the one store every service of this emulator shares
    /// ([`authorization`]). A decision that precedes validation has no handler to read it
    /// in.
    engine: Arc<Eng>,
}

impl<O, Eng> StatedPerOperation<O, Eng> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O, engine: Arc<Eng>) -> Self {
        Self { operation, engine }
    }
}

/// How this service answers `req` before `O`'s handler runs, when it answers it at all.
enum PreHandler {
    /// An access decision refused it: the calling principal's own IAM policies do not allow
    /// the action on the resource the request addresses (see [`authorization`]), or the
    /// account is not entitled to the feature the request addresses (see [`entitlement`]).
    /// Rendered at the 403 the protocol gives an authorization refusal.
    Denied(Refused),
    /// It breaks modelled constraints, worded as [`validation`] states them — the code and
    /// the message, plus the per-field entries the serving backend's form carries beside
    /// them, which are written onto the rendered body.
    Invalid(Vec<Violation>, validation::StatedRefusal),
}

/// `ResourcePolicyBody`'s `@length` maximum, the largest value a recorded clause of this
/// service quotes: the policy document `PutResourcePolicy` carries
/// (`smithy_query(query="shape", shape="ResourcePolicyBody")` gives `@length` 1..20480).
const LARGEST_QUOTED_LENGTH: usize = 20_480;

/// The largest single value one constraint clause of this service quotes.
///
/// A clause states the value that broke the constraint as the request carried it, and a value
/// that BREAKS a declared maximum is longer than that maximum — so a ceiling able to quote the
/// refusal of this model's largest quoted member has to sit above [`LARGEST_QUOTED_LENGTH`].
/// Twice it: a value some way past that member's bound is still quoted whole, while one clause
/// can never carry request-sized content, which makes this a MODEL constant rather than a
/// request-sized one. Past it the framework's own bounded rendering stands, which is the
/// fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_QUOTED_LENGTH;

/// How many member POSITIONS the collection walk may visit and record for one refused
/// request.
///
/// A COLLECTION renders into a clause only when every one of its elements was walked, and the
/// shared walk visits a bounded count of them — sized for the members most models declare,
/// which this model's batch members are past. Stated from [`MAX_QUOTED_VALUE`]: every position
/// a collection renders from contributes at least one byte to that rendering, so no collection
/// a clause of this service can quote needs more positions than the bytes that clause may
/// carry. That keeps this a MODEL constant too, and past it the framework's own count summary
/// stands.
const MAX_WALKED_POSITIONS: usize = MAX_QUOTED_VALUE;

/// This service's pre-handler answer to `req` for the operation `O`: the authorization
/// refusal first, then the account's entitlement to the feature addressed, then the wording
/// of every modelled constraint it breaks. `None` when none of them refuses it — and for a
/// failure that is NOT a refusal (a body the codec cannot read at all, a member of the wrong
/// type), which the framework's own walk answers in its own envelope.
///
/// The ORDER is the one AWS takes, and the reason both access decisions are taken here at
/// all: IAM decides a signed call ahead of the service, and the service decides what the
/// account may use ahead of what the request says, so a caller the first two refuse is told
/// that rather than told its input is malformed — and the framework's centralized walk
/// validates the model's constraints before any handler runs, so no handler could take a
/// decision that precedes it ([`authorization`], [`entitlement`]).
///
/// The collecting half of the validation answer is the tree's shared one,
/// `service_common::validation::refusing_violations_with_rendered_collections_and_echoes_up_to`:
/// one read of the request yields the framework's own violations (the protocol's deserializer
/// for an absent `@required` member, `constraints::validate` over the built input) with each
/// value echo restored to the bytes the caller sent — up to the ceiling this file states
/// ([`MAX_QUOTED_VALUE`]) and with the value of a `@sensitive` member left WITHHELD as that
/// walk recorded it (rule 5) — the request's own collections, rendered from the member
/// positions the walk reached, which is the value a clause states at a COLLECTION member and
/// which no violation carries, and how a clause can state each violation's value, which is
/// what a clause stating the LENGTH a `@length` check counted measures (rule 6). Nothing is
/// re-checked here, and no second copy of that walk lives in this crate: every part is bounded
/// where those bounds are stated.
fn pre_handler<O: Operation, Eng: Send + Sync + 'static>(
    engine: &Eng,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<PreHandler> {
    // The request is READ before the decisions below, and nothing is answered from that
    // reading yet: the authorization decision needs one fact out of it — whether the
    // identifier the route addresses its resource by is inside the modelled format of the
    // member that names it, which is what settles whether the call addresses a resource of
    // this endpoint at all ([`authorization`]). Reading is not answering, so the ORDER a
    // caller sees is unchanged: the access decisions are still taken, and still answered,
    // ahead of every statement about the request's members.
    let (violations, lists, echoes) =
        service_common::validation::refusing_violations_with_rendered_collections_and_echoes_up_to::<O>(
            protocol,
            req,
            MAX_WALKED_POSITIONS,
            MAX_QUOTED_VALUE,
            // A clause of this service quoting a structure states every member the shape
            // declares, with one the request left unset as `null`, and writes a
            // floating-point member the way the service prints one (rule 8) — the same
            // rendering [`validation::float_values`] states for a value quoted on its own,
            // so one request cannot be echoed two ways. An instant keeps the modelled wire
            // form the framework's own walk states.
            service_common::validation::PrintedStructures::MembersDeclared,
            service_common::validation::modelled_instant,
            service_common::validation_message::float_value_text,
        );
    // Everything from here on reads the operation only through the two facts a decision
    // needs — its NAME and its input SCHEMA — so it is compiled ONCE for this service rather
    // than once per operation: an emulator links every service's whole operation set, and a
    // body instantiated per operation is paid for in every binary that links it.
    decided_before_handler(engine, ctx, O::NAME, O::INPUT_SCHEMA, violations, &lists, &echoes)
}

/// The decisions [`pre_handler`] takes once the request has been read: the authorization
/// refusal, the account's entitlement, then the wording of every modelled constraint the
/// request breaks.
fn decided_before_handler<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    name: &'static str,
    input_schema: &'static Schema,
    violations: Vec<Violation>,
    lists: &HashMap<String, String>,
    echoes: &[SubmittedEcho],
) -> Option<PreHandler> {
    if let Some(denial) = authorization::refusal(engine, ctx, name, input_schema, &violations) {
        return Some(PreHandler::Denied(denial));
    }
    // And the account's own entitlement to the feature the request addresses, which the
    // service decides after IAM has let the call through to it ([`entitlement`]).
    if let Some(denial) = entitlement::refusal(engine, ctx, name) {
        return Some(PreHandler::Denied(denial));
    }
    let stated = validation::refusal(
        &violations,
        Some(input_schema),
        validation::echo_of(input_schema),
        lists,
        echoes,
    )?;
    Some(PreHandler::Invalid(violations, stated))
}

/// The response this service answers `req` with when [`pre_handler`] answered it at all, and
/// `None` when the operation's own handler is to run.
///
/// Compiled once for the whole service, like [`decided_before_handler`]: nothing about
/// rendering a refusal depends on which operation was asked.
fn answered_before_handler(
    svc: &dyn Service,
    req: &RtRequest,
    refused: Option<PreHandler>,
) -> Option<RtResponse> {
    match refused? {
        // The status and the envelope stay with the protocol, which gives an
        // authentication/authorization refusal its 403. `Some(denial)` replaces
        // BOTH the code and the message the error carries
        // (`protocol_error_response_with`), so the two fields below are a
        // placeholder the renderer never states: the words and the code a client
        // branches on are the gate's.
        PreHandler::Denied(denial) => Some(svc.definition().refusal_response(
            ProtocolError::Unauthenticated {
                code: crate::state::ACCESS_DENIED_SHAPE,
                message: crate::state::ACCESS_DENIED_SHAPE,
            },
            Some(denial),
            req,
        )),
        // The per-field list travels beside the words because the framework's
        // refusal renderer has no channel for it, so it is written onto the body
        // that renderer produced ([`validation::with_field_list`]) — which leaves
        // the status, the headers and the message with the renderer that owns them.
        PreHandler::Invalid(violations, stated) => {
            let rendered = svc.definition().refusal_response(
                ProtocolError::Invalid(violations),
                Some(stated.refused),
                req,
            );
            Some(validation::with_field_list(rendered, &stated.fields))
        }
    }
}

impl<O, Eng> ErasedOperation for StatedPerOperation<O, Eng>
where
    O: Operation + ErasedOperation,
    Eng: Send + Sync + 'static,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused =
                pre_handler::<O, Eng>(&*self.engine, svc.definition().protocol(), req, ctx);
            // Everything after the read is compiled ONCE for this service rather than once
            // per operation: it reads the operation only through the two facts it needs —
            // its NAME and its input SCHEMA — and runs it through its erased form, which is
            // what keeps 175 copies of this body out of every binary that links the service.
            served(
                &*self.engine,
                &self.operation,
                svc,
                req,
                ctx,
                refused,
                O::NAME,
                O::INPUT_SCHEMA,
            )
            .await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// How this service answers a request once it has been read: the refusals [`pre_handler`]
/// decided, then the idempotency token the request carries, then the operation itself.
///
/// The idempotency token is judged HERE, between the model's own refusals and the handler: a
/// request the model refuses performed no mutation, so its token binds to nothing, and a
/// repeat of one token with other parameters asks for a mutation this service never
/// performed under it ([`client_token`]). A call this service ANSWERS records what its token
/// now stands for.
///
/// Compiled once for the whole service, like [`decided_before_handler`]: `operation` is the
/// erased form every operation of this service is already served through, and `name` and
/// `input_schema` are the only facts about it any decision here needs.
#[allow(clippy::too_many_arguments)]
async fn served<'r, Eng: Send + Sync + 'static>(
    engine: &'r Eng,
    operation: &'r dyn ErasedOperation,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
    refused: Option<PreHandler>,
    name: &'static str,
    input_schema: &'static Schema,
) -> RtResponse {
    if let Some(answered) = answered_before_handler(svc, req, refused) {
        return answered;
    }
    let tokened = client_token::tokened(req, input_schema);
    if let Some(request) = &tokened {
        if let Some(answered) = client_token::refusal(engine, name, request) {
            return answered;
        }
    }
    let answered = operation.run(svc, req, ctx).await;
    // A `METADATA_ONLY` read of an evaluator reports neither of the members its key wraps —
    // not even as empty ones — which no handler of a shape declaring them `@required` can
    // express ([`evaluator_metadata_projection`]). Every other answer passes through as the
    // renderer wrote it.
    let answered = evaluator_metadata_projection::projected(name, req, answered);
    if let Some(request) = &tokened {
        client_token::remember(engine, name, request, answered.status().as_u16());
    }
    answered
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `bedrock-agentcore` — a signing name it SHARES with the
        // AgentCore DATA plane
        // (`services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore`),
        // whose endpoint is `bedrock-agentcore` while this one's is
        // `bedrock-agentcore-control`. The router resolves a request's routing key from
        // its SigV4 credential scope first, so BOTH services see the key
        // `bedrock-agentcore`: claiming on the signing name alone makes each claim the
        // other's traffic, and the router — which refuses rather than guesses — answers
        // `500 AmbiguousService` for every AgentCore request, a code no AWS model
        // carries.
        //
        // Nor can a path segment separate them: the two models publish the SAME first
        // segment for nine resource families (`/memories/…`, `/runtimes/…`,
        // `/browsers/…`, `/code-interpreters/…`, `/identities/…`,
        // `/capacity-providers/…`, `/harnesses/…`, `/payments/…`,
        // `/browser-profiles/…`), and they collide at deeper indexes too.
        //
        // What separates them is what AWS itself dispatches on: the endpoint host, then
        // the `restJson1` route. So this service claims a request whose routing key names
        // THIS endpoint — its signing name, or the `endpointPrefix` a host-addressed,
        // unsigned request resolves to — and whose method + URI its OWN model binds a
        // route for, by the one rule `service-common` states for every service under a
        // shared signing name. The two models bind no identical method + URI pattern, so
        // exactly one of them claims every AgentCore request.
        if service_common::claims_modeled_route(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
            self.definition(),
        ) {
            return true;
        }
        // And a COLLECTION READ of one of the dataset listings — the second request line
        // each of them is addressed by, which this crate's model snapshot binds no route
        // for, so the route half of the claim above cannot see it. See
        // [`dataset_collection_reads`].
        if service_common::routes_to_any(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
        ) && dataset_collection_reads::addressed(parts.method.as_str(), parts.uri.path())
            .is_some()
        {
            return true;
        }
        // And a request addressed to a GATEWAY endpoint of this emulator — the gateway's
        // own endpoint host, whose first label is the gateway's own id, or a path of this
        // emulator's own endpoint naming the gateway plane: both are addresses this
        // service PUBLISHES in a gateway's `gatewayUrl`, and no route key can name
        // either. See [`mcp`]: without this the router answers `404 UnknownService` for a
        // URL this service handed out.
        if mcp::addresses_gateway_endpoint_parts(parts) {
            return true;
        }
        // And a request addressed at THIS EMULATOR's own endpoint with the PATH OF ONE OF A
        // GATEWAY'S TARGETS alone: a client composes a target's path onto the origin of the
        // `gatewayUrl` it holds, and this emulator publishes that endpoint with the gateway
        // named in the path, so the address such a client builds names the target and not the
        // gateway. No route key can name it either, and the gateway it addresses is read off
        // the target the account HOLDS. See [`mcp::gateway_publishing_target_path`].
        //
        // SUBORDINATE to every modelled route, because a target's NAME is the caller's and
        // must shadow no operation: this service's own routes are claimed above, by the
        // model's own rule, and this claim is reached only for a request none of them binds;
        // and a first segment the SIBLING AgentCore plane publishes a resource family under
        // is that plane's address space, which a target name never takes over
        // ([`mcp::names_a_sibling_resource_family`]) — a target of such a name is addressed
        // at the gateway's own published path instead.
        if service_common::routes_to_any(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
        ) && mcp::addresses_a_published_target_path(
            &*self.engine,
            service_common::uri_path(&parts.uri.to_string()),
        ) {
            return true;
        }
        // And a fetch of a CONSENT PORTAL's published page: the portal URL this service
        // hands back in `portalUrl` is opened by whatever browser, probe or test holds it —
        // anonymously, with no credential scope and no target header naming this service,
        // only the path this service itself minted under the plane segment that is this
        // service's alone. See [`consent_portal`].
        if consent_portal::claimed(parts) {
            return true;
        }
        // And a fetch of the address a dataset read announces its CONSOLIDATED FILE at,
        // which this service minted under a plane segment of its own: the URL is
        // presigned against this emulator's endpoint, so no routing key of the model can
        // name it. See [`dataset_download`].
        if dataset_download::claimed(parts) {
            return true;
        }
        // And a fetch of the address a `QUICK_CREATE` PAYMENT CONNECTOR publishes in its
        // `authorizationUrl`, which this service minted under a plane segment of its own
        // and is opened the same way, by whoever holds the URL. See
        // [`payment_connector_authorization`].
        payment_connector_authorization::claimed(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // `ListAgentRuntimeVersionsByCapacityProvider` AUTHORIZES the capacity
        // provider its path names before the request's input is validated: the
        // operation models `AccessDeniedException` (403) and no not-found error, and
        // the recorded service answers 403 `AccessDeniedException` — not 400 — for a
        // `capacityProviderId` that names nothing in the account, including one
        // outside the member's modelled format, which no capacity provider can have.
        //
        // The framework's centralized walk runs the model's constraint validation
        // BEFORE any handler, so a handler cannot take a decision that precedes it;
        // this seam can, which is the only reason the check is reached from here.
        // The rule, and the same refusal for every id that gets past validation,
        // live in the operation's own file. A provider this account holds falls
        // through to the modelled operation below, whose walk validates the request
        // as usual.
        if let Some(id) =
            crate::state::capacity_provider_runtime_versions_id(req.method(), req.uri())
        {
            let unheld = crate::state::service_state(&*self.engine)
                .is_some_and(|state| !state.lock().holds_capacity_provider(&id));
            if unheld {
                return Some(&self.denial as &dyn ErasedOperation);
            }
        }

        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in
        // [`StatedPerOperation`] so a request that breaks a modelled constraint is refused
        // in the words the backend serving THAT operation uses. A key the model does not
        // name resolves to `None` here exactly as it does in the generated table, so the
        // router's routing-error path is unchanged.
        //
        // Ahead of that: a request to a published gateway endpoint host is named as an
        // operation, so the router verifies the credential it carries before anything is
        // served — the router authenticates only what it names an operation for. Nothing
        // in the generated table can name it, because the MCP wire carries no
        // `X-Amz-Target` and this service's model binds no route for its path.
        if mcp::addresses_gateway_endpoint(req) {
            return Some(&self.gateway_mcp);
        }
        // And the path of one of a gateway's targets at this emulator's own endpoint, named
        // as an operation for the same reason: the surface answers it, and the router
        // verifies the credential the request carries before it does. It is read LAST, after
        // the modelled routing key below has named no operation for the request, because a
        // target's NAME is the caller's and must shadow no operation of this service.
        // See [`can_handle`] for the whole rule.
        // And a collection read of a dataset listing, served by the very operation the
        // modelled listing route is served by: the adapter re-presents the request as the
        // modelled one and asks this seam again ([`dataset_collection_reads`]).
        if dataset_collection_reads::addressed(
            req.method(),
            service_common::uri_path(req.uri()),
        )
        .is_some()
        {
            return Some(&self.dataset_collection_read as &dyn ErasedOperation);
        }
        // And a fetch of the consolidated file of one dataset version, named as an
        // operation so the router verifies the signature the announced URL carries in
        // its query before the file is served ([`dataset_download`]).
        if dataset_download::serves(req) {
            return Some(&self.dataset_download as &dyn ErasedOperation);
        }
        if let Ok(key) = self.entry.protocol().routing_key(req) {
            if let Some(operation) = self.stated.get(key) {
                return Some(operation);
            }
        }
        // The target-path address, reached only where the model named no operation at all.
        if mcp::addresses_a_published_target_path(
            &*self.engine,
            service_common::uri_path(req.uri()),
        ) {
            return Some(&self.gateway_mcp);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. A constraint refusal of a modelled operation is already stated by
        // [`StatedPerOperation`], which runs ahead of this walk; this seam states one that
        // reaches the walk anyway — and it states it through the SAME module, so there is
        // one renderer rather than two that can drift.
        //
        // What it cannot know here is the operation: no input schema, so a collection
        // clause states the constraints that failed rather than the element shape's whole
        // set, and the value policy is the one every family but three shows. Both are the
        // conservative choice for a refusal whose operation is unknown.
        //
        // Authentication is the framework's to word: the request never reached a modelled
        // constraint, so there is no clause of this service's to state.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        // A refusal that reaches this seam carries the words alone: the per-field list the
        // policy backend's form states (rule 9 of [`validation`]) is written onto the
        // RENDERED response, which this seam never sees, and the operation it would be
        // about is exactly what is unknown here.
        validation::refusal(
            violations,
            None,
            validation::Echo::Submitted,
            &HashMap::new(),
            // No echo either: the request this seam answers reached no operation, so there
            // is no read of it to have collected one from.
            &[],
        )
        .map(|stated| stated.refused)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        //
        // The addresses this service serves that no modelled operation describes: the
        // page of a stored consent portal, which `portalUrl` publishes for an end user to
        // follow. It is answered here because the router consults this seam before it
        // authenticates anything, which is how AWS serves its own portal host —
        // unauthenticated, and as a web page rather than a modelled API call.
        //
        // WHY THESE TWO ARE NOT NAMED AS OPERATIONS, unlike the gateway and dataset-file
        // planes above. Both are opened by an END USER's browser, which holds no
        // credential of this account and can sign nothing: AWS itself serves them
        // anonymously, so requiring a signature here would make an address this service
        // publishes unreachable by the only client it is published for. What bounds the
        // answer instead is the address: a fetch resolves only the exact path this
        // service minted for ONE resource, whose identifier ends in the ten characters
        // this service derived for it from its name, a mint counter and the instant it
        // was created, and the page renders that resource's own published fields alone —
        // its name, its id, its status and the scopes it asks consent for — never a
        // credential, a secret, another resource, or any other account's state. A path
        // naming no stored resource renders the same not-found page, so neither answer
        // discloses whether some other identifier exists.
        consent_portal::answer(&*self.engine, req)
            // And the authorization address a `QUICK_CREATE` payment connector publishes,
            // served here for the same reason and in the same way.
            .or_else(|| payment_connector_authorization::answer(&*self.engine, req))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained `wrap_operations!` list is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json"
    );

    /// RULE applied to the whole surface: every operation the model declares is served
    /// behind [`StatedPerOperation`], under the same key the generated routing table is
    /// keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to `wrap_operations!` fails here instead of silently
    /// answering a refusal in the framework's wording — and a key spelled differently from
    /// the generated table's fails here instead of silently never being reached by
    /// `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_with_this_services_refusal_wording() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            175,
            "case the model's surface: expected this service's 175 operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape \
                 name; this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.stated.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind \
                 StatedPerOperation; this one is missing from wrap_operations!, so it \
                 answers a refusal in the framework's wording instead of this service's"
            );
        }
    }
}
