// SPDX-License-Identifier: CC0-1.0

//! The resource types the PUBLIC registry holds a record for beside the ones a template of
//! this emulator may declare.
//!
//! ## The rule this module implements
//!
//! The public extension registry "is populated independently of the caller's account": every
//! resource type Amazon Web Services publishes is in EVERY account and Region's registry
//! without anybody registering it, so a registry READ of such a type — `DescribeType`,
//! `ListTypeVersions`, a listing of the registry — answers the type's record rather than the
//! modelled `TypeNotFoundException`, whatever the account has ever deployed. The refusal is
//! reserved for a name the registry holds no record for at all.
//!
//! That is a different question from the one [`super::resource_types`] answers. A template
//! DECLARING a resource type has the owning service create a resource, so the catalogue a
//! submitted template is held to carries only the types a resource of which this emulator
//! really provisions: a type admitted there with no provisioner behind it would leave a stack
//! reporting a resource nothing created. Reading the registry creates nothing, so the registry
//! holds a record for every published type whether or not a resource of it can be deployed
//! here — which is why the two catalogues are not the same set, and why this one is read ONLY
//! by the registry ([`super::registry::aws_published_resource_types`]).
//!
//! What a record carries is what is known about a published type and nothing else: the type is
//! `PUBLIC` and `LIVE`, it has no publisher id, and its `Schema` is the document this registry
//! derives for it ([`super::resource_schema`]) from the properties and the handler block the
//! workspace records for the type. A type the workspace records little for is therefore
//! described by a document carrying little — "a registry record whose schema is absent cannot
//! be told apart from a type that is not registered at all" — and never by a 404.
//!
//! ## Where the names come from
//!
//! Catalog source: the "AWS resource and property types reference" of the CloudFormation User
//! Guide, one entry per published type, with each entry's spelling corroborated by the owning
//! service's own model in this workspace — the namespace segment is that service's
//! CloudFormation name (`com.amazonaws.b2bi#B2BI` publishes `AWS::B2BI::…`) and the resource
//! segment is the resource shape that model binds (`com.amazonaws.b2bi#Capability`,
//! `#Partnership`, `#Profile`, `#Transformer`), which is how
//! [`super::resource_types::AWS_RESOURCE_TYPES`] spells its own entries too.
//!
//! A name this list does not carry is not in this registry: the catalogue is a LIST, so the
//! registry answers the modelled 404 for a name nothing publishes, and the remedy for a
//! published type missing from it is one more entry here rather than a shape test over
//! `AWS::<anything>::<anything>`, which would report a record for a type Amazon Web Services
//! refuses outright.

/// The resource types published OUTSIDE Amazon Web Services' own `AWS::<Service>::…`
/// namespaces that the registry of every account and Region holds a record for.
///
/// Source: the sections of the resource and property types reference outside the `AWS::`
/// namespaces — Alexa's own `Alexa::ASK`, whose single published type is the skill an Alexa
/// Skills Kit developer deploys. Cloud Control API reads the same publisher's namespace as a
/// registered one
/// (`service_com_amazonaws_cloudcontrol_cloudapiservice::state::type_is_registered`), so the
/// registry that REPORTS such a type and the API that acts on one cannot disagree about it.
///
/// Held apart from [`PUBLISHED_RESOURCE_TYPES`] only because the namespace is another
/// publisher's: a record of one is the same public record, built the same way.
pub const PUBLISHED_RESOURCE_TYPES_OF_ANOTHER_PUBLISHER: &[&str] = &["Alexa::ASK::Skill"];

/// Every resource type Amazon Web Services publishes that the public registry holds a record
/// for and [`super::resource_types::AWS_RESOURCE_TYPES`] does not carry, grouped by the
/// service that owns the type and spelled as that service publishes it.
///
/// Each group names the owning service, so a reader can check an entry against that service's
/// own model in this workspace. The groups run the length of the reference rather than one
/// stretch of it — a type is here because the template catalogue does not carry it, not because
/// a particular client asked for it — and the list is still only as complete as its entries: a
/// published type neither catalogue carries is answered with the modelled 404 until it is one
/// more line here.
///
/// The two catalogues state one thing each, so they are DISJOINT (the test below holds them so):
/// a type that gains a provisioner moves to the other one and leaves this list, rather than
/// being carried twice.
pub const PUBLISHED_RESOURCE_TYPES: &[&str] = &[
    // Account access manager, whose model (`com.amazonaws.accountaccess#AWSAccountAccess`)
    // binds the APPLICATION that grants IAM Identity Center principals access to roles across
    // accounts, and the ENTITLEMENT one of those grants.
    "AWS::AccountAccess::Application",
    "AWS::AccountAccess::Entitlement",
    // AWS Amplify: the WEBHOOK that triggers a build of a branch (`CreateWebhook`) and the
    // JOBS resource a deployment of one starts (`StartJob`).
    "AWS::Amplify::Jobs",
    "AWS::Amplify::Webhook",
    // Amplify UI Builder: the CODEGEN JOB that renders an app's components into source code
    // (`StartCodegenJob`), beside the component, form and theme the template catalogue
    // carries.
    "AWS::AmplifyUIBuilder::CodegenJob",
    // Amazon API Gateway's second-generation custom domain names: the DOMAIN NAME itself, the
    // mapping of an api onto a path of one, and the association that grants a private domain
    // name access to a VPC endpoint.
    "AWS::ApiGateway::BasePathMappingV2",
    "AWS::ApiGateway::DomainNameAccessAssociation",
    "AWS::ApiGateway::DomainNameV2",
    // Amazon CloudWatch Application Signals: the DISCOVERY record of the account's
    // application-signals onboarding, beside the three types the template catalogue carries.
    "AWS::ApplicationSignals::Discovery",
    // AWS App Runner: the VPC INGRESS CONNECTION that fronts a private service with a VPC
    // endpoint (`CreateVpcIngressConnection`).
    "AWS::AppRunner::VpcIngressConnection",
    // Amazon AppStream 2.0, whose published types this emulator provisions all but four of:
    // the app block BUILDER that builds an app block, the association of an application with a
    // fleet, and the IMAGE a fleet streams are published here and provisioned nowhere, while
    // the eleven the template catalogue carries are created in that service itself.
    "AWS::AppStream::AppBlockBuilder",
    "AWS::AppStream::ApplicationFleetAssociation",
    "AWS::AppStream::Image",
    // Amazon Managed Service for Prometheus: the SCRAPER that collects metrics from a cluster
    // into a workspace (`CreateScraper`), beside the four types the template catalogue
    // carries.
    "AWS::APS::Scraper",
    // AWS Artifact: the agreement REPORT an account downloads, and the COMPLIANCE INQUIRY
    // raised against one.
    "AWS::Artifact::ComplianceInquiry",
    "AWS::Artifact::Report",
    // Amazon Athena: the SESSION a calculation of a notebook runs in (`StartSession`).
    "AWS::Athena::Session",
    // AWS Audit Manager: the ASSESSMENT run against a framework (`CreateAssessment`).
    "AWS::AuditManager::Assessment",
    // Amazon Web Services' external Anthropic integration: the WORKSPACE an account's access
    // to that provider is held in.
    "AWS::AWSExternalAnthropic::Workspace",
    // AWS B2B Data Interchange, whose model (`com.amazonaws.b2bi#B2BI`) binds all four:
    // the trading CAPABILITY, the PARTNERSHIP that uses one, the trading PROFILE a partnership
    // belongs to, and the TRANSFORMER that maps EDI documents.
    "AWS::B2BI::Capability",
    "AWS::B2BI::Partnership",
    "AWS::B2BI::Profile",
    "AWS::B2BI::Transformer",
    // AWS Backup: the access point of a backup, the audit FRAMEWORK a report plan reports
    // against, and the recovery points a backup produces — the one a managed service holds and
    // the one a vault holds.
    "AWS::Backup::BackupAccessPoint",
    "AWS::Backup::Framework",
    "AWS::Backup::ManagedRecoveryPoint",
    "AWS::Backup::RecoveryPoint",
    // AWS Backup Gateway: the GATEWAY deployed on premises and the VIRTUAL MACHINE one of its
    // hypervisors holds, beside the hypervisor the template catalogue carries.
    "AWS::BackupGateway::Gateway",
    "AWS::BackupGateway::VirtualMachine",
    // AWS Backup search: the SEARCH JOB run over recovery points (`StartSearchJob`) and the
    // export of one's results (`StartSearchResultExportJob`).
    "AWS::BackupSearch::SearchJob",
    "AWS::BackupSearch::SearchResultExportJob",
    // Billing and Cost Management data exports: the EXPORT of billing data and the TABLE it
    // reads from.
    "AWS::BCMDataExports::Export",
    "AWS::BCMDataExports::Table",
    // Billing and Cost Management's pricing calculator: a BILL SCENARIO and the two estimates
    // it is modelled against.
    "AWS::BCMPricingCalculator::BillEstimate",
    "AWS::BCMPricingCalculator::BillScenario",
    "AWS::BCMPricingCalculator::WorkloadEstimate",
    // Amazon Bedrock. The model-facing resources of its own control plane: an ASYNC INVOKE of
    // a model, the ingestion job that fills a data automation library, the prompt router AWS
    // publishes itself, an EVALUATION JOB, one execution of a flow, a FOUNDATION MODEL, a
    // model IMPORTED into the account and the job that imports one, a batch MODEL INVOCATION
    // JOB, and the resource policy attached to a knowledge base. (The RETRIEVAL INSTRUCTION a
    // knowledge base is queried with has moved to the template catalogue: a stack really
    // creates one in Amazon Bedrock Agent's build-time control plane.)
    "AWS::Bedrock::AsyncInvoke",
    "AWS::Bedrock::DataAutomationLibraryIngestionJob",
    "AWS::Bedrock::DefaultPromptRouter",
    "AWS::Bedrock::EvaluationJob",
    "AWS::Bedrock::FlowExecution",
    "AWS::Bedrock::FoundationModel",
    "AWS::Bedrock::ImportedModel",
    "AWS::Bedrock::KnowledgeBasePolicy",
    "AWS::Bedrock::ModelImportJob",
    "AWS::Bedrock::ModelInvocationJob",
    // Amazon Bedrock AgentCore: the API-key credential provider a gateway target authenticates
    // with, and the capacity provider a runtime draws capacity from.
    "AWS::BedrockAgentCore::ApiKeyCredentialProvider",
    "AWS::BedrockAgentCore::CapacityProvider",
    // AWS Chatbot: the two chat-client channel configurations that service publishes beside the
    // custom action the template catalogue carries.
    "AWS::Chatbot::MicrosoftTeamsChannelConfiguration",
    "AWS::Chatbot::SlackChannelConfiguration",
    // AWS CodeArtifact's domain and repository are carried by the template catalogue, so they
    // are not repeated here.
    // Amazon Comprehend: the FLYWHEEL that retrains a custom model. (The custom DOCUMENT
    // CLASSIFIER is carried by the template catalogue, so it is not repeated here.)
    "AWS::Comprehend::Flywheel",
    // Amazon Connect, whose model (`com.amazonaws.connect#AmazonConnectService`) binds the
    // contact-centre estate: what the instance is configured with, and the agents, views and
    // rules that serve its contacts — beside the flows, queues and profiles the template
    // catalogue carries.
    "AWS::Connect::AgentStatus",
    "AWS::Connect::ApprovedOrigin",
    "AWS::Connect::ContactFlowModule",
    "AWS::Connect::EmailAddress",
    "AWS::Connect::EvaluationForm",
    "AWS::Connect::InstanceStorageConfig",
    "AWS::Connect::IntegrationAssociation",
    "AWS::Connect::PhoneNumber",
    "AWS::Connect::PredefinedAttribute",
    "AWS::Connect::Prompt",
    "AWS::Connect::Rule",
    "AWS::Connect::SecurityKey",
    "AWS::Connect::SecurityProfile",
    "AWS::Connect::TaskTemplate",
    "AWS::Connect::View",
    "AWS::Connect::ViewVersion",
    // Amazon Connect outbound campaigns, in both the first and the second generation of that
    // service's own model.
    "AWS::ConnectCampaigns::Campaign",
    "AWS::ConnectCampaignsV2::Campaign",
    // Amazon Connect Customer Profiles: what a profile domain is filled and measured by beside
    // the domain the template catalogue carries.
    "AWS::CustomerProfiles::CalculatedAttributeDefinition",
    "AWS::CustomerProfiles::EventStream",
    "AWS::CustomerProfiles::Integration",
    "AWS::CustomerProfiles::ObjectType",
    // Amazon DataZone, whose model binds the governance estate: the DOMAIN and the units,
    // environments, projects and profiles inside one.
    "AWS::DataZone::Connection",
    "AWS::DataZone::DomainUnit",
    "AWS::DataZone::EnvironmentActions",
    "AWS::DataZone::EnvironmentBlueprintConfiguration",
    "AWS::DataZone::GroupProfile",
    "AWS::DataZone::ProjectMembership",
    "AWS::DataZone::SubscriptionTarget",
    "AWS::DataZone::UserProfile",
    // AWS Deadline Cloud: the render farm and everything a job is scheduled through in one.
    // (The LICENCE ENDPOINT and the METERED PRODUCT of one are not here: the template catalogue
    // carries them, because this emulator creates each in that service itself.)
    "AWS::Deadline::Farm",
    "AWS::Deadline::Fleet",
    "AWS::Deadline::Limit",
    "AWS::Deadline::Monitor",
    "AWS::Deadline::Queue",
    "AWS::Deadline::QueueEnvironment",
    "AWS::Deadline::QueueFleetAssociation",
    "AWS::Deadline::QueueLimitAssociation",
    "AWS::Deadline::StorageProfile",
    // AWS Device Farm: the pools, profiles and projects a test run is configured by.
    "AWS::DeviceFarm::DevicePool",
    "AWS::DeviceFarm::InstanceProfile",
    "AWS::DeviceFarm::NetworkProfile",
    "AWS::DeviceFarm::Project",
    "AWS::DeviceFarm::TestGridProject",
    "AWS::DeviceFarm::VPCEConfiguration",
    // AWS Entity Resolution: the workflows, namespaces and mappings records are matched by.
    "AWS::EntityResolution::IdMappingWorkflow",
    "AWS::EntityResolution::IdNamespace",
    "AWS::EntityResolution::MatchingWorkflow",
    "AWS::EntityResolution::PolicyStatement",
    "AWS::EntityResolution::SchemaMapping",
    // Amazon CloudWatch Evidently: the project an experiment, a feature, a launch and a segment
    // belong to.
    "AWS::Evidently::Experiment",
    "AWS::Evidently::Feature",
    "AWS::Evidently::Launch",
    "AWS::Evidently::Project",
    "AWS::Evidently::Segment",
    // Amazon Forecast: the dataset a forecast is trained on and the group it belongs to.
    "AWS::Forecast::Dataset",
    "AWS::Forecast::DatasetGroup",
    // Amazon Fraud Detector: the detector and the entities, events, labels, lists, outcomes and
    // variables its rules are written against.
    "AWS::FraudDetector::Detector",
    "AWS::FraudDetector::EntityType",
    "AWS::FraudDetector::EventType",
    "AWS::FraudDetector::Label",
    "AWS::FraudDetector::List",
    "AWS::FraudDetector::Outcome",
    "AWS::FraudDetector::Variable",
    // AWS Ground Station: the antenna config, the dataflow endpoint group and the mission
    // profile a contact is scheduled with.
    "AWS::GroundStation::Config",
    "AWS::GroundStation::DataflowEndpointGroup",
    "AWS::GroundStation::MissionProfile",
    // AWS IoT Analytics: the channel, pipeline, data store and dataset a telemetry pipeline is
    // built from.
    "AWS::IoTAnalytics::Channel",
    "AWS::IoTAnalytics::Dataset",
    "AWS::IoTAnalytics::Datastore",
    "AWS::IoTAnalytics::Pipeline",
    // AWS IoT TwinMaker: the workspace a digital twin's component types, entities, scenes and
    // sync jobs live in.
    "AWS::IoTTwinMaker::ComponentType",
    "AWS::IoTTwinMaker::Entity",
    "AWS::IoTTwinMaker::Scene",
    "AWS::IoTTwinMaker::SyncJob",
    "AWS::IoTTwinMaker::Workspace",
    // Amazon Lookout for Metrics and Amazon Lookout for Vision.
    "AWS::LookoutMetrics::Alert",
    "AWS::LookoutMetrics::AnomalyDetector",
    "AWS::LookoutVision::Project",
    // AWS Mainframe Modernization: the application and the runtime environment it is deployed
    // into.
    "AWS::M2::Application",
    "AWS::M2::Environment",
    // AWS Elemental MediaTailor's channels, sources and playback configurations are carried by
    // the template catalogue, so they are not repeated here.
    // Amazon MemoryDB: the MULTI-REGION CLUSTER, beside the cluster, access control, parameters,
    // subnets and users the template catalogue carries.
    "AWS::MemoryDB::MultiRegionCluster",
    // AWS HealthOmics: the two analytic stores a genomics workflow writes, beside the run group,
    // the reference and sequence stores and the workflow the template catalogue carries.
    "AWS::Omics::AnnotationStore",
    "AWS::Omics::VariantStore",
    // AWS Panorama: the appliance package and the application instance deployed onto one.
    "AWS::Panorama::ApplicationInstance",
    "AWS::Panorama::Package",
    // Amazon Personalize's datasets, schemas and solutions are carried by the template
    // catalogue, so they are not repeated here.
    // Amazon Q Business: the application and the index, data sources, plugins, retrievers,
    // permissions and web experience it is assembled from.
    "AWS::QBusiness::Application",
    "AWS::QBusiness::DataAccessor",
    "AWS::QBusiness::DataSource",
    "AWS::QBusiness::Index",
    "AWS::QBusiness::Permission",
    "AWS::QBusiness::Plugin",
    "AWS::QBusiness::Retriever",
    "AWS::QBusiness::WebExperience",
    // Amazon QuickSight: the published assets the template catalogue does not carry — the
    // account's custom permissions, a folder, the refresh schedule a dataset is reloaded on, a
    // topic and a VPC connection.
    "AWS::QuickSight::CustomPermissions",
    "AWS::QuickSight::Folder",
    "AWS::QuickSight::RefreshSchedule",
    "AWS::QuickSight::Topic",
    "AWS::QuickSight::VPCConnection",
    // Amazon Rekognition's collection, project and stream processor are carried by the template
    // catalogue, so they are not repeated here.
    // AWS Resilience Hub: the application and the resiliency policy it is assessed against.
    "AWS::ResilienceHub::App",
    "AWS::ResilienceHub::ResiliencyPolicy",
    // AWS RoboMaker: the robot, its applications and the fleet it is deployed to.
    "AWS::RoboMaker::Fleet",
    "AWS::RoboMaker::Robot",
    "AWS::RoboMaker::RobotApplication",
    "AWS::RoboMaker::SimulationApplication",
    // AWS Support App in Slack.
    "AWS::SupportApp::AccountAlias",
    "AWS::SupportApp::SlackChannelConfiguration",
    "AWS::SupportApp::SlackWorkspaceConfiguration",
    // Amazon Timestream: the SCHEDULED QUERY over the time-series store and the InfluxDB
    // instance that service also offers, beside the database and table the template catalogue
    // carries.
    "AWS::Timestream::InfluxDBInstance",
    "AWS::Timestream::ScheduledQuery",
    // AWS Transfer Family: the WEB APP that fronts a server, beside the server, its users and
    // workflows and the trading-partnership resources the template catalogue carries.
    "AWS::Transfer::WebApp",
    // Amazon Connect Voice ID.
    "AWS::VoiceID::Domain",
    // Amazon Q in Connect (Wisdom): the assistant, its association with a knowledge base, and
    // the knowledge base itself.
    "AWS::Wisdom::Assistant",
    "AWS::Wisdom::AssistantAssociation",
    "AWS::Wisdom::KnowledgeBase",
    // Amazon WorkSpaces Secure Browser: the portal and the settings and identity resources it
    // is composed of.
    "AWS::WorkSpacesWeb::BrowserSettings",
    "AWS::WorkSpacesWeb::IdentityProvider",
    "AWS::WorkSpacesWeb::IpAccessSettings",
    "AWS::WorkSpacesWeb::NetworkSettings",
    "AWS::WorkSpacesWeb::Portal",
    "AWS::WorkSpacesWeb::TrustStore",
    "AWS::WorkSpacesWeb::UserAccessLoggingSettings",
    "AWS::WorkSpacesWeb::UserSettings",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry of both catalogues is spelled as a resource TYPE — three non-empty
    /// `::`-separated segments — and is carried once, so neither a duplicate nor a malformed
    /// name can reach a registry record.
    #[test]
    fn the_catalogue_is_a_set_of_type_names() {
        let mut seen: Vec<&str> = Vec::new();
        for type_name in PUBLISHED_RESOURCE_TYPES
            .iter()
            .chain(PUBLISHED_RESOURCE_TYPES_OF_ANOTHER_PUBLISHER)
        {
            let segments: Vec<&str> = type_name.split("::").collect();
            assert!(
                segments.len() == 3 && segments.iter().all(|segment| !segment.is_empty()),
                "entry {type_name:?}: expected three non-empty `::`-separated segments, got \
                 {segments:?}"
            );
            assert!(
                !seen.contains(type_name),
                "entry {type_name:?}: expected one occurrence in the catalogue, found more"
            );
            seen.push(type_name);
        }
    }

    /// The two catalogues state one thing each: a type a template may declare is carried by
    /// the template catalogue, and this list carries the published types that one does not, so
    /// no name is in both.
    #[test]
    fn the_two_catalogues_are_disjoint() {
        let template = super::super::resource_types::AWS_RESOURCE_TYPES;
        let carried_twice: Vec<&str> = PUBLISHED_RESOURCE_TYPES
            .iter()
            .copied()
            .filter(|type_name| template.contains(type_name))
            .collect();
        assert!(
            carried_twice.is_empty(),
            "expected the registry-only catalogue to carry only what the template catalogue \
             does not, found {carried_twice:?} in both"
        );
    }

    /// The two catalogues are about two different publishers: every entry of the second one is
    /// outside Amazon Web Services' own namespace, and every entry of the first is inside it.
    #[test]
    fn each_catalogue_holds_its_own_publishers_namespace() {
        const AWS_NAMESPACE: &str = "AWS::";
        for type_name in PUBLISHED_RESOURCE_TYPES {
            assert!(
                type_name.starts_with(AWS_NAMESPACE),
                "entry {type_name:?}: expected a type of the AWS namespace"
            );
        }
        for type_name in PUBLISHED_RESOURCE_TYPES_OF_ANOTHER_PUBLISHER {
            assert!(
                !type_name.starts_with(AWS_NAMESPACE),
                "entry {type_name:?}: expected a type of another publisher's namespace"
            );
        }
    }
}
