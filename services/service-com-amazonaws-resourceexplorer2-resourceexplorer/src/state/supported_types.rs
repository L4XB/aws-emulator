// SPDX-License-Identifier: CC0-1.0

//! The supported-type CATALOGUE Resource Explorer publishes.
//!
//! `ListSupportedResourceTypes` "retrieves a list of all resource types currently
//! supported by Amazon Web Services Resource Explorer" and its `ResourceTypes` member is
//! "the list of resource types supported by Resource Explorer"
//! (`smithy_query(query="operation",operation="ListSupportedResourceTypes")`), so what it
//! answers is service-wide METADATA: every type an index is able to hold, whatever the
//! account holds and whatever any one deployment of this emulator implements. It is
//! therefore static data of this service — nothing here is read from or written to the
//! store — and it is a SUPERSET of [`super::owners`], the far smaller set of types a
//! Region's index in this emulator actually reports resources for.
//!
//! Each row carries the three members `SupportedResourceType` declares: `ResourceType`,
//! the "unique identifier of the resource type" in Resource Explorer's
//! `<service>:<type>` form; `Service`, "the Amazon Web Services service that is
//! associated with the resource type", which is that identifier's first segment and so is
//! derived here rather than stored twice; and `CFNResourceTypes`, "the CloudFormation
//! resource type identifiers for this resource type, such as `AWS::EC2::Instance`" —
//! a LIST, because one Resource Explorer type can cover several CloudFormation types
//! (`datasync:location` is one per location flavour) and a type CloudFormation does not
//! model at all carries none.
//!
//! An identifier's type segment is the resource's WHOLE path as its ARN spells it, so a
//! type that lives under another is published as `<service>:<parent>/<child>` — a row of
//! its own, beside the parent's row, never folded into it. That is why
//! `apigateway:restapis/resources` and `apigateway:restapis/resources/methods`,
//! `appconfig:application` and `appconfig:application/configurationprofile`, and
//! `appsync:apis` and `appsync:apis/channelNamespace` are each two entries with their own
//! `CFNResourceTypes`: a client that enumerates the catalogue to validate a resource-type
//! filter has to find the child there as well as the parent. The path is the ARN's and not a
//! guess from the type's name, so a keyspace's table is `cassandra:keyspace/table` and that
//! table's stream `cassandra:keyspace/table/stream`, never `cassandra:table`; and because
//! membership is per identifier, a child may be published where its parent is NOT
//! (`cleanrooms:membership/privacybudgettemplate` is a row and `cleanrooms:membership` is
//! not). Where the ARN abbreviates the type segment the identifier abbreviates it too, so a
//! SIP media application is `chime:sma` and a Voice Connector `chime:vc` rather than the words
//! their CloudFormation identifiers spell.
//!
//! Membership is the published SET and nothing else: a row belongs here exactly when the
//! service publishes that identifier, so a type it does not index carries no row even when
//! CloudFormation models the resource and the parent IS published (`AWS::ApiGateway::Model`
//! under `apigateway:restapis`), and a published type carries EVERY CloudFormation identifier
//! registered for it rather than only the most obvious one (`backup:backup-vault` covers
//! the logically air-gapped vault as well as the plain one). Membership is per IDENTIFIER and
//! never per namespace: a service that publishes several types carries a row for each of them,
//! so a namespace is published whole rather than represented by whichever of its rows happens
//! to be written down here.
//!
//! A CloudFormation type is therefore never evidence FOR a row either: the catalogue follows
//! what the service indexes, not what CloudFormation models, so a resource type the service
//! does not publish is absent even where a CloudFormation type for it exists. The reference
//! below lists more identifiers than the service's own answer carries, and the recorded
//! `ListSupportedResourceTypes` response is what settles a disagreement: it carries no
//! `cloudfront:streaming-distribution` and no `codebuild:report-group` row, though
//! CloudFormation models `AWS::CloudFront::StreamingDistribution` and
//! `AWS::CodeBuild::ReportGroup`, so neither identifier is a row here. The same holds where a
//! namespace is published only in PART: CloudFormation models a resource for every CloudFront
//! key group, public key and key-value store, for each of AWS Config's aggregators,
//! conformance packs and stored queries, and for most of what an Amazon Connect instance
//! contains, and the service's answer publishes none of those identifiers while publishing
//! `cloudfront:cache-policy`, `config:config-rule`, `connect:instance`,
//! `connect:instance/queue`, `connect:instance/rule` and `connect:instance/task-template`.
//! Membership is the published set in BOTH directions, so a row whose identifier the answer
//! does not carry is dropped from here exactly as a missing one is added — which is why a
//! namespace the service has stopped indexing carries no row at all, however many resources
//! CloudFormation still models for it. A row whose type
//! CloudFormation models no resource for carries an EMPTY `cfn_resource_types`, which the
//! operation publishes as an absent `CFNResourceTypes` member rather than as an empty list.
//!
//! Source: Resource Explorer's published "Supported resource types" reference, which
//! lists the `<service>:<type>` identifier and the CloudFormation type of every type the
//! service indexes. [`CATALOGUE`] is held in ascending `ResourceType` order, which is the
//! order the operation publishes it in; [`is_sorted`] is the invariant that says so.

/// One row of the published catalogue: a resource type Resource Explorer supports.
#[derive(Debug, Clone, Copy)]
pub struct CatalogueEntry {
    /// `SupportedResourceType$ResourceType`: the `<service>:<type>` identifier.
    pub resource_type: &'static str,
    /// `SupportedResourceType$CFNResourceTypes`: the CloudFormation type identifiers
    /// this type is registered under, which is empty for a type CloudFormation does not
    /// model.
    pub cfn_resource_types: &'static [&'static str],
}

impl CatalogueEntry {
    /// `SupportedResourceType$Service` for this row.
    pub fn service(&self) -> &'static str {
        service_of(self.resource_type)
    }
}

/// The service namespace a `<service>:<type>` resource-type identifier names: everything
/// before its first colon.
///
/// The ONE place that split is made, so the `Service` the catalogue publishes and the
/// `Service` an indexed resource is reported with cannot disagree.
pub fn service_of(resource_type: &str) -> &str {
    resource_type
        .split_once(':')
        .map_or(resource_type, |(service, _)| service)
}

/// Whether `entries` are in the ascending `ResourceType` order this catalogue is
/// published in, with no identifier listed twice.
///
/// A caller may diff or binary-search the catalogue, so the order is part of the answer
/// rather than an accident of how the rows are written down.
pub fn is_sorted(entries: &[CatalogueEntry]) -> bool {
    entries
        .windows(2)
        .all(|pair| pair[0].resource_type < pair[1].resource_type)
}

/// One catalogue row, written out once per supported type below.
const fn entry(
    resource_type: &'static str,
    cfn_resource_types: &'static [&'static str],
) -> CatalogueEntry {
    CatalogueEntry {
        resource_type,
        cfn_resource_types,
    }
}

/// Resource Explorer's supported-type catalogue, ascending by `ResourceType`.
pub const CATALOGUE: &[CatalogueEntry] = &[
    entry("access-analyzer:analyzer", &["AWS::AccessAnalyzer::Analyzer"]),
    entry(
        "acm-pca:certificate-authority",
        &["AWS::ACMPCA::CertificateAuthority"],
    ),
    entry("acm:certificate", &["AWS::CertificateManager::Certificate"]),
    entry("airflow:environment", &["AWS::MWAA::Environment"]),
    entry("amplify:apps", &["AWS::Amplify::App"]),
    entry("amplify:apps/branches", &["AWS::Amplify::Branch"]),
    entry("amplify:apps/domains", &["AWS::Amplify::Domain"]),
    entry("aoss:collection", &["AWS::OpenSearchServerless::Collection"]),
    entry("apigateway:apis", &["AWS::ApiGatewayV2::Api"]),
    entry(
        "apigateway:apis/integrations",
        &["AWS::ApiGatewayV2::Integration"],
    ),
    entry("apigateway:apis/routes", &["AWS::ApiGatewayV2::Route"]),
    entry("apigateway:apis/stages", &["AWS::ApiGatewayV2::Stage"]),
    entry("apigateway:restapis", &["AWS::ApiGateway::RestApi"]),
    entry(
        "apigateway:restapis/deployments",
        &["AWS::ApiGateway::Deployment"],
    ),
    entry(
        "apigateway:restapis/resources",
        &["AWS::ApiGateway::Resource"],
    ),
    // A method is a resource of its own under the resource it answers on, so it is
    // published beside its parent rather than folded into it.
    entry(
        "apigateway:restapis/resources/methods",
        &["AWS::ApiGateway::Method"],
    ),
    entry("apigateway:restapis/stages", &["AWS::ApiGateway::Stage"]),
    entry("apigateway:vpclinks", &["AWS::ApiGateway::VpcLink"]),
    entry(
        "app-integrations:application",
        &["AWS::AppIntegrations::Application"],
    ),
    entry(
        "app-integrations:data-integration",
        &["AWS::AppIntegrations::DataIntegration"],
    ),
    entry(
        "app-integrations:event-integration",
        &["AWS::AppIntegrations::EventIntegration"],
    ),
    entry("appconfig:application", &["AWS::AppConfig::Application"]),
    // A configuration profile and an environment both live under the application that owns
    // them, so each identifier carries that whole path.
    entry(
        "appconfig:application/configurationprofile",
        &["AWS::AppConfig::ConfigurationProfile"],
    ),
    entry(
        "appconfig:application/environment",
        &["AWS::AppConfig::Environment"],
    ),
    entry(
        "appconfig:deploymentstrategy",
        &["AWS::AppConfig::DeploymentStrategy"],
    ),
    entry("appconfig:extension", &["AWS::AppConfig::Extension"]),
    entry(
        "appconfig:extensionassociation",
        &["AWS::AppConfig::ExtensionAssociation"],
    ),
    entry("appflow:flow", &["AWS::AppFlow::Flow"]),
    // `application-signals` is its own service namespace, and `appl` sorts after `appf` and
    // before `appr`, so its row falls between the AppFlow and App Runner blocks.
    entry(
        "application-signals:slo",
        &["AWS::ApplicationSignals::ServiceLevelObjective"],
    ),
    entry(
        "apprunner:autoscalingconfiguration",
        &["AWS::AppRunner::AutoScalingConfiguration"],
    ),
    // A connection to a source-code provider is indexed, and CloudFormation models no
    // resource for one.
    entry("apprunner:connection", &[]),
    entry("apprunner:service", &["AWS::AppRunner::Service"]),
    entry("apprunner:vpcconnector", &["AWS::AppRunner::VpcConnector"]),
    entry("appstream:app-block", &["AWS::AppStream::AppBlock"]),
    entry(
        "appstream:app-block-builder",
        &["AWS::AppStream::AppBlockBuilder"],
    ),
    entry("appstream:application", &["AWS::AppStream::Application"]),
    entry("appstream:fleet", &["AWS::AppStream::Fleet"]),
    entry("appstream:image-builder", &["AWS::AppStream::ImageBuilder"]),
    entry("appstream:stack", &["AWS::AppStream::Stack"]),
    entry("appsync:apis", &["AWS::AppSync::GraphQLApi"]),
    // A channel namespace is addressed under the API that owns it, so it is published under
    // that whole path beside the API's own row.
    entry(
        "appsync:apis/channelNamespace",
        &["AWS::AppSync::ChannelNamespace"],
    ),
    entry("aps:rulegroupsnamespace", &["AWS::APS::RuleGroupsNamespace"]),
    entry("aps:workspace", &["AWS::APS::Workspace"]),
    entry(
        "arc-zonal-shift:autoshift-observer-notification-status",
        &["AWS::ARCZonalShift::AutoshiftObserverNotificationStatus"],
    ),
    entry("athena:datacatalog", &["AWS::Athena::DataCatalog"]),
    entry("athena:workgroup", &["AWS::Athena::WorkGroup"]),
    entry("auditmanager:assessment", &["AWS::AuditManager::Assessment"]),
    entry(
        "autoscaling:autoScalingGroup",
        &["AWS::AutoScaling::AutoScalingGroup"],
    ),
    // `b2bi` starts with a digit, which sorts ahead of every letter, so its rows open the
    // `b` block rather than following `backup`.
    entry("b2bi:capability", &["AWS::B2BI::Capability"]),
    entry("b2bi:profile", &["AWS::B2BI::Profile"]),
    entry("b2bi:transformer", &["AWS::B2BI::Transformer"]),
    // `backup-gateway` is its own service namespace, and `-` sorts before `:`, so its rows
    // are published ahead of every `backup:` row.
    entry(
        "backup-gateway:hypervisor",
        &["AWS::BackupGateway::Hypervisor"],
    ),
    entry("backup:backup-plan", &["AWS::Backup::BackupPlan"]),
    // One supported type, every CloudFormation type registered for a backup vault: a
    // logically air-gapped vault is a vault of the same Resource Explorer type.
    entry(
        "backup:backup-vault",
        &[
            "AWS::Backup::LogicallyAirGappedBackupVault",
            "AWS::Backup::BackupVault",
        ],
    ),
    entry("backup:report-plan", &["AWS::Backup::ReportPlan"]),
    entry(
        "batch:compute-environment",
        &["AWS::Batch::ComputeEnvironment"],
    ),
    entry("batch:job-definition", &["AWS::Batch::JobDefinition"]),
    entry("batch:job-queue", &["AWS::Batch::JobQueue"]),
    entry("batch:scheduling-policy", &["AWS::Batch::SchedulingPolicy"]),
    entry("bcm-data-exports:export", &["AWS::BCMDataExports::Export"]),
    entry(
        "bedrock-agentcore:runtime",
        &["AWS::BedrockAgentCore::Runtime"],
    ),
    entry("bedrock:agent", &["AWS::Bedrock::Agent"]),
    entry("bedrock:agent-alias", &["AWS::Bedrock::AgentAlias"]),
    entry(
        "bedrock:application-inference-profile",
        &["AWS::Bedrock::ApplicationInferenceProfile"],
    ),
    entry(
        "bedrock:data-automation-project",
        &["AWS::Bedrock::DataAutomationProject"],
    ),
    entry("bedrock:flow", &["AWS::Bedrock::Flow"]),
    // A flow alias lives under the flow it points at, so it carries that whole path.
    entry("bedrock:flow/alias", &["AWS::Bedrock::FlowAlias"]),
    entry("bedrock:guardrail", &["AWS::Bedrock::Guardrail"]),
    entry("bedrock:knowledge-base", &["AWS::Bedrock::KnowledgeBase"]),
    entry("bedrock:prompt", &["AWS::Bedrock::Prompt"]),
    // A prompt router carries the CloudFormation identifier it is registered under, which
    // does not repeat the identifier's own wording.
    entry(
        "bedrock:prompt-router",
        &["AWS::Bedrock::IntelligentPromptRouter"],
    ),
    entry("budgets:budget", &["AWS::Budgets::Budget"]),
    // An action lives under the budget it acts on, so it is published under that whole path
    // beside the budget's own row.
    entry("budgets:budget/action", &["AWS::Budgets::BudgetsAction"]),
    entry("cassandra:keyspace", &["AWS::Cassandra::Keyspace"]),
    // A table lives in the keyspace that holds it, a stream on the table it tracks and a
    // user-defined type in the keyspace that declares it, so each is published under the
    // whole path its ARN spells rather than directly under the service.
    entry("cassandra:keyspace/table", &["AWS::Cassandra::Table"]),
    entry(
        "cassandra:keyspace/table/stream",
        &["AWS::Cassandra::Stream"],
    ),
    entry("ce:anomalymonitor", &["AWS::CE::AnomalyMonitor"]),
    entry("ce:anomalysubscription", &["AWS::CE::AnomalySubscription"]),
    entry("chime:app-instance", &["AWS::Chime::AppInstance"]),
    // A bot and a user are both addressed under the app instance that holds them.
    entry("chime:app-instance/bot", &["AWS::Chime::AppInstanceBot"]),
    entry("chime:app-instance/user", &["AWS::Chime::AppInstanceUser"]),
    entry(
        "chime:media-insights-pipeline-configuration",
        &["AWS::Chime::MediaInsightsPipelineConfiguration"],
    ),
    entry(
        "chime:media-pipeline-kinesis-video-stream-pool",
        &["AWS::Chime::MediaPipelineKinesisVideoStreamPool"],
    ),
    // A SIP media application and a Voice Connector are published under the abbreviated type
    // segment their ARNs use, not under the words the CloudFormation identifier spells.
    entry("chime:sma", &["AWS::Chime::SipMediaApplication"]),
    entry("chime:vc", &["AWS::Chime::VoiceConnector"]),
    // `cleanrooms-ml` is its own service namespace, and `-` sorts before `:`, so its row is
    // published ahead of every `cleanrooms:` row.
    entry(
        "cleanrooms-ml:training-dataset",
        &["AWS::CleanRoomsML::TrainingDataset"],
    ),
    entry("cleanrooms:collaboration", &["AWS::CleanRooms::Collaboration"]),
    entry(
        "cleanrooms:configuredtable",
        &["AWS::CleanRooms::ConfiguredTable"],
    ),
    // Everything a collaboration member owns is addressed under the membership that holds it,
    // so each of those types is published under that whole path beside the membership's row.
    entry(
        "cleanrooms:membership/privacybudgettemplate",
        &["AWS::CleanRooms::PrivacyBudgetTemplate"],
    ),
    entry("cloud9:environment", &["AWS::Cloud9::EnvironmentEC2"]),
    entry("cloudformation:stack", &["AWS::CloudFormation::Stack"]),
    entry("cloudformation:stackset", &["AWS::CloudFormation::StackSet"]),
    entry("cloudfront:cache-policy", &["AWS::CloudFront::CachePolicy"]),
    entry(
        "cloudfront:continuous-deployment-policy",
        &["AWS::CloudFront::ContinuousDeploymentPolicy"],
    ),
    entry("cloudfront:distribution", &["AWS::CloudFront::Distribution"]),
    entry("cloudfront:function", &["AWS::CloudFront::Function"]),
    entry(
        "cloudfront:origin-access-control",
        &["AWS::CloudFront::OriginAccessControl"],
    ),
    entry(
        "cloudfront:origin-access-identity",
        &["AWS::CloudFront::CloudFrontOriginAccessIdentity"],
    ),
    entry(
        "cloudfront:origin-request-policy",
        &["AWS::CloudFront::OriginRequestPolicy"],
    ),
    entry(
        "cloudfront:realtime-log-config",
        &["AWS::CloudFront::RealtimeLogConfig"],
    ),
    entry(
        "cloudfront:response-headers-policy",
        &["AWS::CloudFront::ResponseHeadersPolicy"],
    ),
    entry("cloudtrail:channel", &["AWS::CloudTrail::Channel"]),
    entry(
        "cloudtrail:eventdatastore",
        &["AWS::CloudTrail::EventDataStore"],
    ),
    entry("cloudtrail:trail", &["AWS::CloudTrail::Trail"]),
    entry("cloudwatch:alarm", &["AWS::CloudWatch::Alarm"]),
    entry("cloudwatch:dashboard", &["AWS::CloudWatch::Dashboard"]),
    entry("cloudwatch:insight-rule", &["AWS::CloudWatch::InsightRule"]),
    entry("cloudwatch:metric-stream", &["AWS::CloudWatch::MetricStream"]),
    entry("codeartifact:domain", &["AWS::CodeArtifact::Domain"]),
    entry("codeartifact:repository", &["AWS::CodeArtifact::Repository"]),
    entry("codebuild:project", &["AWS::CodeBuild::Project"]),
    entry("codecommit:repository", &["AWS::CodeCommit::Repository"]),
    entry(
        "codeconnections:connection",
        &["AWS::CodeConnections::Connection"],
    ),
    entry("codedeploy:application", &["AWS::CodeDeploy::Application"]),
    entry(
        "codedeploy:deploymentconfig",
        &["AWS::CodeDeploy::DeploymentConfig"],
    ),
    entry(
        "codeguru-profiler:profilingGroup",
        &["AWS::CodeGuruProfiler::ProfilingGroup"],
    ),
    entry(
        "codeguru-reviewer:association",
        &["AWS::CodeGuruReviewer::RepositoryAssociation"],
    ),
    entry("codepipeline:pipeline", &["AWS::CodePipeline::Pipeline"]),
    entry("codepipeline:webhook", &["AWS::CodePipeline::Webhook"]),
    entry(
        "codestar-connections:connection",
        &["AWS::CodeStarConnections::Connection"],
    ),
    entry("cognito-identity:identitypool", &["AWS::Cognito::IdentityPool"]),
    entry("cognito-idp:userpool", &["AWS::Cognito::UserPool"]),
    entry(
        "comprehend:document-classifier",
        &["AWS::Comprehend::DocumentClassifier"],
    ),
    // CloudFormation models no resource for an entity recognizer, so its row carries no
    // CloudFormation identifier.
    entry("comprehend:entity-recognizer", &[]),
    entry("comprehend:flywheel", &["AWS::Comprehend::Flywheel"]),
    entry("config:config-rule", &["AWS::Config::ConfigRule"]),
    entry("connect:instance", &["AWS::Connect::Instance"]),
    // Everything an Amazon Connect instance contains is addressed under that instance, so
    // each of those types is published under the instance path it lives on.
    entry("connect:instance/queue", &["AWS::Connect::Queue"]),
    entry("connect:instance/rule", &["AWS::Connect::Rule"]),
    entry(
        "connect:instance/task-template",
        &["AWS::Connect::TaskTemplate"],
    ),
    entry("connect:phone-number", &["AWS::Connect::PhoneNumber"]),
    entry("databrew:dataset", &["AWS::DataBrew::Dataset"]),
    entry("databrew:job", &["AWS::DataBrew::Job"]),
    entry("databrew:project", &["AWS::DataBrew::Project"]),
    entry("databrew:recipe", &["AWS::DataBrew::Recipe"]),
    entry("databrew:ruleset", &["AWS::DataBrew::Ruleset"]),
    entry("databrew:schedule", &["AWS::DataBrew::Schedule"]),
    entry("dataexchange:data-sets", &["AWS::DataExchange::DataSet"]),
    entry("datapipeline:pipeline", &["AWS::DataPipeline::Pipeline"]),
    // One Resource Explorer type, one CloudFormation type per location flavour.
    entry(
        "datasync:location",
        &[
            "AWS::DataSync::LocationEFS",
            "AWS::DataSync::LocationFSxLustre",
            "AWS::DataSync::LocationFSxONTAP",
            "AWS::DataSync::LocationFSxOpenZFS",
            "AWS::DataSync::LocationFSxWindows",
            "AWS::DataSync::LocationHDFS",
            "AWS::DataSync::LocationNFS",
            "AWS::DataSync::LocationObjectStorage",
            "AWS::DataSync::LocationS3",
            "AWS::DataSync::LocationSMB",
        ],
    ),
    entry("datasync:task", &["AWS::DataSync::Task"]),
    entry("datazone:domain", &["AWS::DataZone::Domain"]),
    entry("dax:cache", &["AWS::DAX::Cluster"]),
    entry("dax:parametergroup", &["AWS::DAX::ParameterGroup"]),
    entry("dax:subnetgroup", &["AWS::DAX::SubnetGroup"]),
    entry("detective:graph", &["AWS::Detective::Graph"]),
    entry(
        "devicefarm:instanceprofile",
        &["AWS::DeviceFarm::InstanceProfile"],
    ),
    entry("devicefarm:project", &["AWS::DeviceFarm::Project"]),
    entry(
        "devicefarm:testgrid-project",
        &["AWS::DeviceFarm::TestGridProject"],
    ),
    entry("dlm:policy", &["AWS::DLM::LifecyclePolicy"]),
    entry("dms:cert", &["AWS::DMS::Certificate"]),
    entry("dms:endpoint", &["AWS::DMS::Endpoint"]),
    entry("dms:es", &["AWS::DMS::EventSubscription"]),
    entry("dms:rep", &["AWS::DMS::ReplicationInstance"]),
    entry("dms:subgrp", &["AWS::DMS::ReplicationSubnetGroup"]),
    entry("dms:task", &["AWS::DMS::ReplicationTask"]),
    entry("docdb-elastic:cluster", &["AWS::DocDBElastic::Cluster"]),
    entry(
        "ds:directory",
        &[
            "AWS::DirectoryService::MicrosoftAD",
            "AWS::DirectoryService::SimpleAD",
        ],
    ),
    entry("dynamodb:table", &["AWS::DynamoDB::Table"]),
    entry(
        "ec2:capacity-reservation",
        &["AWS::EC2::CapacityReservation"],
    ),
    entry("ec2:carrier-gateway", &["AWS::EC2::CarrierGateway"]),
    entry("ec2:client-vpn-endpoint", &["AWS::EC2::ClientVpnEndpoint"]),
    entry("ec2:customer-gateway", &["AWS::EC2::CustomerGateway"]),
    entry("ec2:dedicated-host", &["AWS::EC2::Host"]),
    entry("ec2:dhcp-options", &["AWS::EC2::DHCPOptions"]),
    entry(
        "ec2:egress-only-internet-gateway",
        &["AWS::EC2::EgressOnlyInternetGateway"],
    ),
    entry("ec2:elastic-ip", &["AWS::EC2::EIP"]),
    entry("ec2:fleet", &["AWS::EC2::EC2Fleet"]),
    // An AMI is indexed, and CloudFormation models no resource for one.
    entry("ec2:image", &[]),
    entry("ec2:instance", &["AWS::EC2::Instance"]),
    entry(
        "ec2:instance-connect-endpoint",
        &["AWS::EC2::InstanceConnectEndpoint"],
    ),
    entry(
        "ec2:instance-event-window",
        &["AWS::EC2::InstanceEventWindow"],
    ),
    entry("ec2:internet-gateway", &["AWS::EC2::InternetGateway"]),
    entry("ec2:ipam", &["AWS::EC2::IPAM"]),
    entry("ec2:ipam-pool", &["AWS::EC2::IPAMPool"]),
    entry(
        "ec2:ipam-resource-discovery",
        &["AWS::EC2::IPAMResourceDiscovery"],
    ),
    entry(
        "ec2:ipam-resource-discovery-association",
        &["AWS::EC2::IPAMResourceDiscoveryAssociation"],
    ),
    entry("ec2:ipam-scope", &["AWS::EC2::IPAMScope"]),
    entry("ec2:key-pair", &["AWS::EC2::KeyPair"]),
    entry("ec2:launch-template", &["AWS::EC2::LaunchTemplate"]),
    entry("ec2:natgateway", &["AWS::EC2::NatGateway"]),
    entry("ec2:network-acl", &["AWS::EC2::NetworkAcl"]),
    entry(
        "ec2:network-insights-access-scope",
        &["AWS::EC2::NetworkInsightsAccessScope"],
    ),
    entry(
        "ec2:network-insights-access-scope-analysis",
        &["AWS::EC2::NetworkInsightsAccessScopeAnalysis"],
    ),
    entry(
        "ec2:network-insights-analysis",
        &["AWS::EC2::NetworkInsightsAnalysis"],
    ),
    entry(
        "ec2:network-insights-path",
        &["AWS::EC2::NetworkInsightsPath"],
    ),
    entry("ec2:network-interface", &["AWS::EC2::NetworkInterface"]),
    entry("ec2:placement-group", &["AWS::EC2::PlacementGroup"]),
    entry("ec2:prefix-list", &["AWS::EC2::PrefixList"]),
    entry("ec2:route-table", &["AWS::EC2::RouteTable"]),
    entry("ec2:security-group", &["AWS::EC2::SecurityGroup"]),
    entry(
        "ec2:security-group-rule",
        &[
            "AWS::EC2::SecurityGroupEgress",
            "AWS::EC2::SecurityGroupIngress",
        ],
    ),
    // An EBS snapshot is indexed, and CloudFormation models no resource for one.
    entry("ec2:snapshot", &[]),
    entry("ec2:spot-fleet-request", &["AWS::EC2::SpotFleet"]),
    entry("ec2:subnet", &["AWS::EC2::Subnet"]),
    entry(
        "ec2:traffic-mirror-filter",
        &["AWS::EC2::TrafficMirrorFilter"],
    ),
    entry(
        "ec2:traffic-mirror-session",
        &["AWS::EC2::TrafficMirrorSession"],
    ),
    entry(
        "ec2:traffic-mirror-target",
        &["AWS::EC2::TrafficMirrorTarget"],
    ),
    entry("ec2:transit-gateway", &["AWS::EC2::TransitGateway"]),
    entry(
        "ec2:transit-gateway-attachment",
        &["AWS::EC2::TransitGatewayAttachment"],
    ),
    entry(
        "ec2:transit-gateway-multicast-domain",
        &["AWS::EC2::TransitGatewayMulticastDomain"],
    ),
    entry(
        "ec2:transit-gateway-route-table",
        &["AWS::EC2::TransitGatewayRouteTable"],
    ),
    entry(
        "ec2:verified-access-endpoint",
        &["AWS::EC2::VerifiedAccessEndpoint"],
    ),
    entry(
        "ec2:verified-access-group",
        &["AWS::EC2::VerifiedAccessGroup"],
    ),
    entry(
        "ec2:verified-access-instance",
        &["AWS::EC2::VerifiedAccessInstance"],
    ),
    entry(
        "ec2:verified-access-trust-provider",
        &["AWS::EC2::VerifiedAccessTrustProvider"],
    ),
    entry("ec2:volume", &["AWS::EC2::Volume"]),
    entry("ec2:vpc", &["AWS::EC2::VPC"]),
    entry("ec2:vpc-endpoint", &["AWS::EC2::VPCEndpoint"]),
    entry(
        "ec2:vpc-endpoint-connection-notification",
        &["AWS::EC2::VPCEndpointConnectionNotification"],
    ),
    entry(
        "ec2:vpc-endpoint-service",
        &["AWS::EC2::VPCEndpointService"],
    ),
    entry("ec2:vpc-flow-log", &["AWS::EC2::FlowLog"]),
    entry(
        "ec2:vpc-peering-connection",
        &["AWS::EC2::VPCPeeringConnection"],
    ),
    entry("ec2:vpn-connection", &["AWS::EC2::VPNConnection"]),
    entry("ec2:vpn-gateway", &["AWS::EC2::VPNGateway"]),
    entry("ecr-public:repository", &["AWS::ECR::PublicRepository"]),
    entry(
        "ecr:pull-through-cache-rule",
        &["AWS::ECR::PullThroughCacheRule"],
    ),
    entry("ecr:repository", &["AWS::ECR::Repository"]),
    entry("ecs:capacity-provider", &["AWS::ECS::CapacityProvider"]),
    entry("ecs:cluster", &["AWS::ECS::Cluster"]),
    entry("ecs:service", &["AWS::ECS::Service"]),
    entry("ecs:task-definition", &["AWS::ECS::TaskDefinition"]),
    entry("ecs:task-set", &["AWS::ECS::TaskSet"]),
    entry("eks:accessentry", &["AWS::EKS::AccessEntry"]),
    entry("eks:addon", &["AWS::EKS::Addon"]),
    entry("eks:cluster", &["AWS::EKS::Cluster"]),
    entry("eks:fargateprofile", &["AWS::EKS::FargateProfile"]),
    entry(
        "eks:identityproviderconfig",
        &["AWS::EKS::IdentityProviderConfig"],
    ),
    entry("eks:nodegroup", &["AWS::EKS::Nodegroup"]),
    entry(
        "eks:podidentityassociation",
        &["AWS::EKS::PodIdentityAssociation"],
    ),
    entry("elasticache:cluster", &["AWS::ElastiCache::CacheCluster"]),
    entry(
        "elasticache:globalreplicationgroup",
        &["AWS::ElastiCache::GlobalReplicationGroup"],
    ),
    entry(
        "elasticache:parametergroup",
        &["AWS::ElastiCache::ParameterGroup"],
    ),
    entry(
        "elasticache:replicationgroup",
        &["AWS::ElastiCache::ReplicationGroup"],
    ),
    entry(
        "elasticache:serverlesscache",
        &["AWS::ElastiCache::ServerlessCache"],
    ),
    entry("elasticache:subnetgroup", &["AWS::ElastiCache::SubnetGroup"]),
    entry("elasticache:user", &["AWS::ElastiCache::User"]),
    entry("elasticache:usergroup", &["AWS::ElastiCache::UserGroup"]),
    entry(
        "elasticbeanstalk:application",
        &["AWS::ElasticBeanstalk::Application"],
    ),
    entry(
        "elasticbeanstalk:applicationversion",
        &["AWS::ElasticBeanstalk::ApplicationVersion"],
    ),
    entry(
        "elasticbeanstalk:configurationtemplate",
        &["AWS::ElasticBeanstalk::ConfigurationTemplate"],
    ),
    entry(
        "elasticbeanstalk:environment",
        &["AWS::ElasticBeanstalk::Environment"],
    ),
    entry("elasticfilesystem:access-point", &["AWS::EFS::AccessPoint"]),
    entry("elasticfilesystem:file-system", &["AWS::EFS::FileSystem"]),
    entry(
        "elasticloadbalancing:listener",
        &["AWS::ElasticLoadBalancingV2::Listener"],
    ),
    entry(
        "elasticloadbalancing:listener-rule",
        &["AWS::ElasticLoadBalancingV2::ListenerRule"],
    ),
    entry(
        "elasticloadbalancing:loadbalancer",
        &[
            "AWS::ElasticLoadBalancing::LoadBalancer",
            "AWS::ElasticLoadBalancingV2::LoadBalancer",
        ],
    ),
    entry(
        "elasticloadbalancing:targetgroup",
        &["AWS::ElasticLoadBalancingV2::TargetGroup"],
    ),
    entry(
        "elasticloadbalancing:truststore",
        &["AWS::ElasticLoadBalancingV2::TrustStore"],
    ),
    entry("elasticmapreduce:cluster", &["AWS::EMR::Cluster"]),
    entry("elasticmapreduce:studio", &["AWS::EMR::Studio"]),
    entry(
        "entityresolution:idmappingworkflow",
        &["AWS::EntityResolution::IdMappingWorkflow"],
    ),
    entry(
        "entityresolution:matchingworkflow",
        &["AWS::EntityResolution::MatchingWorkflow"],
    ),
    entry(
        "entityresolution:schemamapping",
        &["AWS::EntityResolution::SchemaMapping"],
    ),
    entry(
        "es:domain",
        &[
            "AWS::Elasticsearch::Domain",
            "AWS::OpenSearchService::Domain",
        ],
    ),
    entry("events:api-destination", &["AWS::Events::ApiDestination"]),
    entry("events:archive", &["AWS::Events::Archive"]),
    entry("events:connection", &["AWS::Events::Connection"]),
    entry("events:endpoint", &["AWS::Events::Endpoint"]),
    entry("events:event-bus", &["AWS::Events::EventBus"]),
    entry("events:rule", &["AWS::Events::Rule"]),
    entry("evidently:project", &["AWS::Evidently::Project"]),
    entry(
        "evidently:project/experiment",
        &["AWS::Evidently::Experiment"],
    ),
    entry("evidently:project/feature", &["AWS::Evidently::Feature"]),
    entry("evidently:project/launch", &["AWS::Evidently::Launch"]),
    entry("evidently:segment", &["AWS::Evidently::Segment"]),
    entry("finspace:environment", &["AWS::FinSpace::Environment"]),
    entry(
        "firehose:deliverystream",
        &["AWS::KinesisFirehose::DeliveryStream"],
    ),
    entry("fis:experiment-template", &["AWS::FIS::ExperimentTemplate"]),
    entry("fms:policy", &["AWS::FMS::Policy"]),
    entry("forecast:dataset", &["AWS::Forecast::Dataset"]),
    entry("forecast:dataset-group", &["AWS::Forecast::DatasetGroup"]),
    entry("frauddetector:detector", &["AWS::FraudDetector::Detector"]),
    entry(
        "frauddetector:entity-type",
        &["AWS::FraudDetector::EntityType"],
    ),
    entry(
        "frauddetector:event-type",
        &["AWS::FraudDetector::EventType"],
    ),
    entry("frauddetector:label", &["AWS::FraudDetector::Label"]),
    entry("frauddetector:outcome", &["AWS::FraudDetector::Outcome"]),
    entry("frauddetector:variable", &["AWS::FraudDetector::Variable"]),
    entry("fsx:file-system", &["AWS::FSx::FileSystem"]),
    entry("fsx:snapshot", &["AWS::FSx::Snapshot"]),
    entry(
        "fsx:storage-virtual-machine",
        &["AWS::FSx::StorageVirtualMachine"],
    ),
    entry("fsx:volume", &["AWS::FSx::Volume"]),
    entry("gamelift:alias", &["AWS::GameLift::Alias"]),
    entry("gamelift:build", &["AWS::GameLift::Build"]),
    entry(
        "gamelift:containergroupdefinition",
        &["AWS::GameLift::ContainerGroupDefinition"],
    ),
    entry("gamelift:fleet", &["AWS::GameLift::Fleet"]),
    entry(
        "gamelift:gamesessionqueue",
        &["AWS::GameLift::GameSessionQueue"],
    ),
    entry("gamelift:location", &["AWS::GameLift::Location"]),
    entry(
        "gamelift:matchmakingconfiguration",
        &["AWS::GameLift::MatchmakingConfiguration"],
    ),
    entry(
        "gamelift:matchmakingruleset",
        &["AWS::GameLift::MatchmakingRuleSet"],
    ),
    entry("gamelift:script", &["AWS::GameLift::Script"]),
    entry("geo:api-key", &["AWS::Location::APIKey"]),
    entry(
        "geo:geofence-collection",
        &["AWS::Location::GeofenceCollection"],
    ),
    entry("geo:map", &["AWS::Location::Map"]),
    entry("geo:place-index", &["AWS::Location::PlaceIndex"]),
    entry("geo:route-calculator", &["AWS::Location::RouteCalculator"]),
    entry("geo:tracker", &["AWS::Location::Tracker"]),
    entry("glacier:vaults", &["AWS::Glacier::Vault"]),
    entry(
        "globalaccelerator:accelerator",
        &["AWS::GlobalAccelerator::Accelerator"],
    ),
    entry(
        "globalaccelerator:accelerator/listener",
        &["AWS::GlobalAccelerator::Listener"],
    ),
    entry(
        "globalaccelerator:accelerator/listener/endpoint-group",
        &["AWS::GlobalAccelerator::EndpointGroup"],
    ),
    entry("glue:connection", &["AWS::Glue::Connection"]),
    entry("glue:crawler", &["AWS::Glue::Crawler"]),
    entry("glue:database", &["AWS::Glue::Database"]),
    entry("glue:devEndpoint", &["AWS::Glue::DevEndpoint"]),
    entry("glue:job", &["AWS::Glue::Job"]),
    entry("glue:mlTransform", &["AWS::Glue::MLTransform"]),
    entry("glue:registry", &["AWS::Glue::Registry"]),
    entry("glue:schema", &["AWS::Glue::Schema"]),
    entry("glue:table", &["AWS::Glue::Table"]),
    entry("glue:trigger", &["AWS::Glue::Trigger"]),
    entry("glue:workflow", &["AWS::Glue::Workflow"]),
    entry("grafana:workspace", &["AWS::Grafana::Workspace"]),
    entry(
        "greengrass:components",
        &["AWS::GreengrassV2::ComponentVersion"],
    ),
    entry("greengrass:deployments", &["AWS::GreengrassV2::Deployment"]),
    entry("greengrass:groups", &["AWS::Greengrass::Group"]),
    entry("groundstation:config", &["AWS::GroundStation::Config"]),
    entry(
        "groundstation:dataflow-endpoint-group",
        &["AWS::GroundStation::DataflowEndpointGroup"],
    ),
    entry(
        "groundstation:mission-profile",
        &["AWS::GroundStation::MissionProfile"],
    ),
    entry("guardduty:detector", &["AWS::GuardDuty::Detector"]),
    entry("guardduty:detector/filter", &["AWS::GuardDuty::Filter"]),
    entry("guardduty:detector/ipset", &["AWS::GuardDuty::IPSet"]),
    entry(
        "guardduty:detector/threatintelset",
        &["AWS::GuardDuty::ThreatIntelSet"],
    ),
    entry(
        "guardduty:malware-protection-plan",
        &["AWS::GuardDuty::MalwareProtectionPlan"],
    ),
    entry("healthlake:datastore", &["AWS::HealthLake::FHIRDatastore"]),
    entry("iam:group", &["AWS::IAM::Group"]),
    entry("iam:instance-profile", &["AWS::IAM::InstanceProfile"]),
    entry("iam:oidc-provider", &["AWS::IAM::OIDCProvider"]),
    entry("iam:policy", &["AWS::IAM::ManagedPolicy"]),
    entry("iam:role", &["AWS::IAM::Role"]),
    entry("iam:saml-provider", &["AWS::IAM::SAMLProvider"]),
    entry("iam:server-certificate", &["AWS::IAM::ServerCertificate"]),
    entry("iam:user", &["AWS::IAM::User"]),
    entry("imagebuilder:component", &["AWS::ImageBuilder::Component"]),
    entry(
        "imagebuilder:container-recipe",
        &["AWS::ImageBuilder::ContainerRecipe"],
    ),
    entry(
        "imagebuilder:distribution-configuration",
        &["AWS::ImageBuilder::DistributionConfiguration"],
    ),
    entry("imagebuilder:image", &["AWS::ImageBuilder::Image"]),
    entry(
        "imagebuilder:image-pipeline",
        &["AWS::ImageBuilder::ImagePipeline"],
    ),
    entry(
        "imagebuilder:image-recipe",
        &["AWS::ImageBuilder::ImageRecipe"],
    ),
    entry(
        "imagebuilder:infrastructure-configuration",
        &["AWS::ImageBuilder::InfrastructureConfiguration"],
    ),
    entry(
        "imagebuilder:lifecycle-policy",
        &["AWS::ImageBuilder::LifecyclePolicy"],
    ),
    entry("imagebuilder:workflow", &["AWS::ImageBuilder::Workflow"]),
    entry("inspector2:filter", &["AWS::InspectorV2::Filter"]),
    entry("internetmonitor:monitor", &["AWS::InternetMonitor::Monitor"]),
    entry("iot:authorizer", &["AWS::IoT::Authorizer"]),
    entry("iot:billinggroup", &["AWS::IoT::BillingGroup"]),
    entry("iot:cacert", &["AWS::IoT::CACertificate"]),
    entry("iot:cert", &["AWS::IoT::Certificate"]),
    entry("iot:custommetric", &["AWS::IoT::CustomMetric"]),
    entry("iot:dimension", &["AWS::IoT::Dimension"]),
    entry("iot:domainconfiguration", &["AWS::IoT::DomainConfiguration"]),
    entry("iot:fleetmetric", &["AWS::IoT::FleetMetric"]),
    entry("iot:jobtemplate", &["AWS::IoT::JobTemplate"]),
    entry("iot:mitigationaction", &["AWS::IoT::MitigationAction"]),
    entry("iot:policy", &["AWS::IoT::Policy"]),
    entry(
        "iot:provisioningtemplate",
        &["AWS::IoT::ProvisioningTemplate"],
    ),
    entry("iot:rolealias", &["AWS::IoT::RoleAlias"]),
    entry("iot:rule", &["AWS::IoT::TopicRule"]),
    entry("iot:scheduledaudit", &["AWS::IoT::ScheduledAudit"]),
    entry("iot:securityprofile", &["AWS::IoT::SecurityProfile"]),
    entry("iot:thing", &["AWS::IoT::Thing"]),
    entry("iot:thinggroup", &["AWS::IoT::ThingGroup"]),
    entry("iot:thingtype", &["AWS::IoT::ThingType"]),
    entry(
        "iot:topicruledestination",
        &["AWS::IoT::TopicRuleDestination"],
    ),
    entry("iotanalytics:channel", &["AWS::IoTAnalytics::Channel"]),
    entry("iotanalytics:dataset", &["AWS::IoTAnalytics::Dataset"]),
    entry("iotanalytics:datastore", &["AWS::IoTAnalytics::Datastore"]),
    entry("iotanalytics:pipeline", &["AWS::IoTAnalytics::Pipeline"]),
    entry("iotevents:alarmModel", &["AWS::IoTEvents::AlarmModel"]),
    entry("iotevents:detectorModel", &["AWS::IoTEvents::DetectorModel"]),
    entry("iotevents:input", &["AWS::IoTEvents::Input"]),
    entry("iotfleethub:application", &["AWS::IoTFleetHub::Application"]),
    entry("iotfleetwise:campaign", &["AWS::IoTFleetWise::Campaign"]),
    entry(
        "iotfleetwise:decoder-manifest",
        &["AWS::IoTFleetWise::DecoderManifest"],
    ),
    entry("iotfleetwise:fleet", &["AWS::IoTFleetWise::Fleet"]),
    entry(
        "iotfleetwise:model-manifest",
        &["AWS::IoTFleetWise::ModelManifest"],
    ),
    entry(
        "iotfleetwise:signal-catalog",
        &["AWS::IoTFleetWise::SignalCatalog"],
    ),
    entry("iotfleetwise:vehicle", &["AWS::IoTFleetWise::Vehicle"]),
    entry("iotsitewise:asset", &["AWS::IoTSiteWise::Asset"]),
    entry("iotsitewise:asset-model", &["AWS::IoTSiteWise::AssetModel"]),
    entry("iotsitewise:dashboard", &["AWS::IoTSiteWise::Dashboard"]),
    entry("iotsitewise:gateway", &["AWS::IoTSiteWise::Gateway"]),
    entry("iotsitewise:portal", &["AWS::IoTSiteWise::Portal"]),
    entry("iotsitewise:project", &["AWS::IoTSiteWise::Project"]),
    entry("iottwinmaker:workspace", &["AWS::IoTTwinMaker::Workspace"]),
    entry(
        "iottwinmaker:workspace/component-type",
        &["AWS::IoTTwinMaker::ComponentType"],
    ),
    entry(
        "iottwinmaker:workspace/entity",
        &["AWS::IoTTwinMaker::Entity"],
    ),
    entry(
        "iottwinmaker:workspace/scene",
        &["AWS::IoTTwinMaker::Scene"],
    ),
    entry("ivs:channel", &["AWS::IVS::Channel"]),
    entry(
        "ivs:encoder-configuration",
        &["AWS::IVS::EncoderConfiguration"],
    ),
    entry("ivs:playback-key-pair", &["AWS::IVS::PlaybackKeyPair"]),
    entry(
        "ivs:playback-restriction-policy",
        &["AWS::IVS::PlaybackRestrictionPolicy"],
    ),
    entry("ivs:public-key", &["AWS::IVS::PublicKey"]),
    entry(
        "ivs:recording-configuration",
        &["AWS::IVS::RecordingConfiguration"],
    ),
    entry("ivs:stage", &["AWS::IVS::Stage"]),
    entry(
        "ivs:storage-configuration",
        &["AWS::IVS::StorageConfiguration"],
    ),
    entry("ivs:stream-key", &["AWS::IVS::StreamKey"]),
    entry(
        "ivschat:logging-configuration",
        &["AWS::IVSChat::LoggingConfiguration"],
    ),
    entry("ivschat:room", &["AWS::IVSChat::Room"]),
    entry("kafka:cluster", &["AWS::MSK::Cluster"]),
    entry("kafka:configuration", &["AWS::MSK::Configuration"]),
    entry("kafka:replicator", &["AWS::MSK::Replicator"]),
    entry("kafka:vpc-connection", &["AWS::MSK::VpcConnection"]),
    entry("kafkaconnect:connector", &["AWS::KafkaConnect::Connector"]),
    entry(
        "kafkaconnect:custom-plugin",
        &["AWS::KafkaConnect::CustomPlugin"],
    ),
    entry(
        "kafkaconnect:worker-configuration",
        &["AWS::KafkaConnect::WorkerConfiguration"],
    ),
    entry("kendra:index", &["AWS::Kendra::Index"]),
    entry("kendra:index/data-source", &["AWS::Kendra::DataSource"]),
    entry("kendra:index/faq", &["AWS::Kendra::Faq"]),
    entry("kinesis:stream", &["AWS::Kinesis::Stream"]),
    entry("kinesis:stream/consumer", &["AWS::Kinesis::StreamConsumer"]),
    entry(
        "kinesisanalytics:application",
        &["AWS::KinesisAnalyticsV2::Application"],
    ),
    entry("kinesisvideo:channel", &["AWS::KinesisVideo::SignalingChannel"]),
    entry("kinesisvideo:stream", &["AWS::KinesisVideo::Stream"]),
    entry("kms:alias", &["AWS::KMS::Alias"]),
    entry("kms:key", &["AWS::KMS::Key"]),
    entry(
        "lambda:code-signing-config",
        &["AWS::Lambda::CodeSigningConfig"],
    ),
    entry(
        "lambda:event-source-mapping",
        &["AWS::Lambda::EventSourceMapping"],
    ),
    entry("lambda:function", &["AWS::Lambda::Function"]),
    entry("lambda:layer", &["AWS::Lambda::LayerVersion"]),
    entry("lex:bot", &["AWS::Lex::Bot"]),
    entry("lex:bot-alias", &["AWS::Lex::BotAlias"]),
    entry(
        "license-manager:license-configuration",
        &["AWS::LicenseManager::LicenseConfiguration"],
    ),
    // A delivery joins a log source to a destination, and each of the three is published in
    // its own right.
    entry("logs:delivery", &["AWS::Logs::Delivery"]),
    entry(
        "logs:delivery-destination",
        &["AWS::Logs::DeliveryDestination"],
    ),
    entry("logs:delivery-source", &["AWS::Logs::DeliverySource"]),
    entry("logs:destination", &["AWS::Logs::Destination"]),
    entry("logs:log-group", &["AWS::Logs::LogGroup"]),
    entry("lookoutvision:project", &["AWS::LookoutVision::Project"]),
    entry("m2:application", &["AWS::M2::Application"]),
    entry("m2:environment", &["AWS::M2::Environment"]),
    entry("macie2:allow-list", &["AWS::Macie::AllowList"]),
    entry(
        "macie2:custom-data-identifier",
        &["AWS::Macie::CustomDataIdentifier"],
    ),
    entry("macie2:findings-filter", &["AWS::Macie::FindingsFilter"]),
    entry("mediaconnect:bridge", &["AWS::MediaConnect::Bridge"]),
    entry("mediaconnect:flow", &["AWS::MediaConnect::Flow"]),
    entry("mediaconnect:gateway", &["AWS::MediaConnect::Gateway"]),
    entry("mediaconvert:jobTemplates", &["AWS::MediaConvert::JobTemplate"]),
    entry("mediaconvert:presets", &["AWS::MediaConvert::Preset"]),
    entry("mediaconvert:queues", &["AWS::MediaConvert::Queue"]),
    entry("medialive:channel", &["AWS::MediaLive::Channel"]),
    entry("medialive:input", &["AWS::MediaLive::Input"]),
    entry(
        "medialive:inputSecurityGroup",
        &["AWS::MediaLive::InputSecurityGroup"],
    ),
    entry("medialive:multiplex", &["AWS::MediaLive::Multiplex"]),
    entry("mediapackage-vod:assets", &["AWS::MediaPackage::Asset"]),
    entry(
        "mediapackage-vod:packaging_configurations",
        &["AWS::MediaPackage::PackagingConfiguration"],
    ),
    entry(
        "mediapackage-vod:packaging_groups",
        &["AWS::MediaPackage::PackagingGroup"],
    ),
    entry("mediapackage:channels", &["AWS::MediaPackage::Channel"]),
    entry(
        "mediapackage:origin_endpoints",
        &["AWS::MediaPackage::OriginEndpoint"],
    ),
    entry(
        "mediapackagev2:channelGroup",
        &["AWS::MediaPackageV2::ChannelGroup"],
    ),
    entry(
        "mediapackagev2:channelGroup/channel",
        &["AWS::MediaPackageV2::Channel"],
    ),
    entry(
        "mediapackagev2:channelGroup/channel/originEndpoint",
        &["AWS::MediaPackageV2::OriginEndpoint"],
    ),
    entry("mediastore:container", &["AWS::MediaStore::Container"]),
    entry("mediatailor:channel", &["AWS::MediaTailor::Channel"]),
    entry(
        "mediatailor:playbackConfiguration",
        &["AWS::MediaTailor::PlaybackConfiguration"],
    ),
    entry(
        "mediatailor:sourceLocation",
        &["AWS::MediaTailor::SourceLocation"],
    ),
    entry("memorydb:acl", &["AWS::MemoryDB::ACL"]),
    entry("memorydb:cluster", &["AWS::MemoryDB::Cluster"]),
    entry(
        "memorydb:multiregioncluster",
        &["AWS::MemoryDB::MultiRegionCluster"],
    ),
    entry("memorydb:parametergroup", &["AWS::MemoryDB::ParameterGroup"]),
    entry("memorydb:subnetgroup", &["AWS::MemoryDB::SubnetGroup"]),
    entry("memorydb:user", &["AWS::MemoryDB::User"]),
    entry("mq:broker", &["AWS::AmazonMQ::Broker"]),
    entry("mq:configuration", &["AWS::AmazonMQ::Configuration"]),
    entry("network-firewall:firewall", &["AWS::NetworkFirewall::Firewall"]),
    entry(
        "network-firewall:firewall-policy",
        &["AWS::NetworkFirewall::FirewallPolicy"],
    ),
    entry(
        "network-firewall:stateful-rulegroup",
        &["AWS::NetworkFirewall::RuleGroup"],
    ),
    entry(
        "network-firewall:stateless-rulegroup",
        &["AWS::NetworkFirewall::RuleGroup"],
    ),
    entry(
        "network-firewall:tls-inspection-configuration",
        &["AWS::NetworkFirewall::TLSInspectionConfiguration"],
    ),
    entry(
        "networkmanager:connect-peer",
        &["AWS::NetworkManager::ConnectPeer"],
    ),
    entry(
        "networkmanager:core-network",
        &["AWS::NetworkManager::CoreNetwork"],
    ),
    entry("networkmanager:device", &["AWS::NetworkManager::Device"]),
    entry(
        "networkmanager:global-network",
        &["AWS::NetworkManager::GlobalNetwork"],
    ),
    entry("networkmanager:link", &["AWS::NetworkManager::Link"]),
    entry("networkmanager:site", &["AWS::NetworkManager::Site"]),
    entry("oam:link", &["AWS::Oam::Link"]),
    entry("oam:sink", &["AWS::Oam::Sink"]),
    entry("omics:annotationStore", &["AWS::Omics::AnnotationStore"]),
    entry("omics:referenceStore", &["AWS::Omics::ReferenceStore"]),
    entry("omics:runGroup", &["AWS::Omics::RunGroup"]),
    entry("omics:sequenceStore", &["AWS::Omics::SequenceStore"]),
    entry("omics:variantStore", &["AWS::Omics::VariantStore"]),
    entry("omics:workflow", &["AWS::Omics::Workflow"]),
    entry("organizations:account", &["AWS::Organizations::Account"]),
    entry("organizations:ou", &["AWS::Organizations::OrganizationalUnit"]),
    entry("organizations:policy", &["AWS::Organizations::Policy"]),
    entry("osis:pipeline", &["AWS::OSIS::Pipeline"]),
    entry(
        "pca-connector-ad:connector",
        &["AWS::PCAConnectorAD::Connector"],
    ),
    entry(
        "pca-connector-ad:directory-registration",
        &["AWS::PCAConnectorAD::DirectoryRegistration"],
    ),
    entry("personalize:dataset", &["AWS::Personalize::Dataset"]),
    entry(
        "personalize:dataset-group",
        &["AWS::Personalize::DatasetGroup"],
    ),
    entry("personalize:schema", &["AWS::Personalize::Schema"]),
    entry("personalize:solution", &["AWS::Personalize::Solution"]),
    entry("pipes:pipe", &["AWS::Pipes::Pipe"]),
    entry("profile:domain", &["AWS::CustomerProfiles::Domain"]),
    entry(
        "proton:environment-template",
        &["AWS::Proton::EnvironmentTemplate"],
    ),
    entry("proton:service-template", &["AWS::Proton::ServiceTemplate"]),
    entry("qbusiness:application", &["AWS::QBusiness::Application"]),
    // Everything a Q Business application contains is addressed under that application, so
    // each of those types is published under the application path it lives on.
    entry(
        "qbusiness:application/data-source",
        &["AWS::QBusiness::DataSource"],
    ),
    entry("qbusiness:application/index", &["AWS::QBusiness::Index"]),
    entry("qbusiness:application/plugin", &["AWS::QBusiness::Plugin"]),
    entry(
        "qbusiness:application/retriever",
        &["AWS::QBusiness::Retriever"],
    ),
    entry(
        "qbusiness:application/web-experience",
        &["AWS::QBusiness::WebExperience"],
    ),
    entry("qldb:ledger", &["AWS::QLDB::Ledger"]),
    entry("qldb:stream", &["AWS::QLDB::Stream"]),
    entry("quicksight:analysis", &["AWS::QuickSight::Analysis"]),
    entry("quicksight:dashboard", &["AWS::QuickSight::Dashboard"]),
    entry("quicksight:dataset", &["AWS::QuickSight::DataSet"]),
    entry("quicksight:datasource", &["AWS::QuickSight::DataSource"]),
    entry("quicksight:template", &["AWS::QuickSight::Template"]),
    entry("quicksight:theme", &["AWS::QuickSight::Theme"]),
    entry("ram:resource-share", &["AWS::RAM::ResourceShare"]),
    entry("rbin:rule", &["AWS::Rbin::Rule"]),
    entry("rds:cluster", &["AWS::RDS::DBCluster"]),
    entry("rds:cluster-pg", &["AWS::RDS::DBClusterParameterGroup"]),
    entry("rds:cluster-snapshot", &["AWS::RDS::DBClusterSnapshot"]),
    entry("rds:db", &["AWS::RDS::DBInstance"]),
    entry("rds:db-proxy", &["AWS::RDS::DBProxy"]),
    entry("rds:db-proxy-endpoint", &["AWS::RDS::DBProxyEndpoint"]),
    entry("rds:es", &["AWS::RDS::EventSubscription"]),
    entry("rds:global-cluster", &["AWS::RDS::GlobalCluster"]),
    entry("rds:integration", &["AWS::RDS::Integration"]),
    entry("rds:og", &["AWS::RDS::OptionGroup"]),
    entry("rds:pg", &["AWS::RDS::DBParameterGroup"]),
    entry("rds:secgrp", &["AWS::RDS::DBSecurityGroup"]),
    entry("rds:snapshot", &["AWS::RDS::DBSnapshot"]),
    entry("rds:subgrp", &["AWS::RDS::DBSubnetGroup"]),
    entry(
        "redshift-serverless:namespace",
        &["AWS::RedshiftServerless::Namespace"],
    ),
    entry(
        "redshift-serverless:workgroup",
        &["AWS::RedshiftServerless::Workgroup"],
    ),
    entry("redshift:cluster", &["AWS::Redshift::Cluster"]),
    entry(
        "redshift:eventsubscription",
        &["AWS::Redshift::EventSubscription"],
    ),
    entry(
        "redshift:parametergroup",
        &["AWS::Redshift::ClusterParameterGroup"],
    ),
    entry(
        "redshift:scheduledaction",
        &["AWS::Redshift::ScheduledAction"],
    ),
    entry(
        "redshift:securitygroup",
        &["AWS::Redshift::ClusterSecurityGroup"],
    ),
    entry("redshift:snapshot", &["AWS::Redshift::ClusterSnapshot"]),
    entry(
        "redshift:subnetgroup",
        &["AWS::Redshift::ClusterSubnetGroup"],
    ),
    entry(
        "refactor-spaces:environment",
        &["AWS::RefactorSpaces::Environment"],
    ),
    // An application, a route and a service all live under the environment that holds them.
    entry(
        "refactor-spaces:environment/application",
        &["AWS::RefactorSpaces::Application"],
    ),
    entry(
        "refactor-spaces:environment/route",
        &["AWS::RefactorSpaces::Route"],
    ),
    entry(
        "refactor-spaces:environment/service",
        &["AWS::RefactorSpaces::Service"],
    ),
    entry("rekognition:collection", &["AWS::Rekognition::Collection"]),
    entry("rekognition:project", &["AWS::Rekognition::Project"]),
    entry(
        "rekognition:streamprocessor",
        &["AWS::Rekognition::StreamProcessor"],
    ),
    entry("resiliencehub:app", &["AWS::ResilienceHub::App"]),
    entry(
        "resiliencehub:resiliency-policy",
        &["AWS::ResilienceHub::ResiliencyPolicy"],
    ),
    entry(
        "resource-explorer-2:index",
        &["AWS::ResourceExplorer2::Index"],
    ),
    entry("resource-explorer-2:view", &["AWS::ResourceExplorer2::View"]),
    entry("resource-groups:group", &["AWS::ResourceGroups::Group"]),
    entry(
        "robomaker:robot-application",
        &["AWS::RoboMaker::RobotApplication"],
    ),
    entry(
        "robomaker:simulation-application",
        &["AWS::RoboMaker::SimulationApplication"],
    ),
    entry("rolesanywhere:profile", &["AWS::RolesAnywhere::Profile"]),
    entry(
        "rolesanywhere:trust-anchor",
        &["AWS::RolesAnywhere::TrustAnchor"],
    ),
    entry(
        "route53-recovery-control:cluster",
        &["AWS::Route53RecoveryControl::Cluster"],
    ),
    entry(
        "route53-recovery-control:controlpanel",
        &["AWS::Route53RecoveryControl::ControlPanel"],
    ),
    entry(
        "route53-recovery-control:routingcontrol",
        &["AWS::Route53RecoveryControl::RoutingControl"],
    ),
    entry(
        "route53-recovery-control:safetyrule",
        &["AWS::Route53RecoveryControl::SafetyRule"],
    ),
    entry(
        "route53-recovery-readiness:cell",
        &["AWS::Route53RecoveryReadiness::Cell"],
    ),
    entry(
        "route53-recovery-readiness:readinesscheck",
        &["AWS::Route53RecoveryReadiness::ReadinessCheck"],
    ),
    entry(
        "route53-recovery-readiness:recoverygroup",
        &["AWS::Route53RecoveryReadiness::RecoveryGroup"],
    ),
    entry(
        "route53-recovery-readiness:resourceset",
        &["AWS::Route53RecoveryReadiness::ResourceSet"],
    ),
    entry("route53:healthcheck", &["AWS::Route53::HealthCheck"]),
    entry("route53:hostedzone", &["AWS::Route53::HostedZone"]),
    entry(
        "route53profiles:profile",
        &["AWS::Route53Profiles::Profile"],
    ),
    entry(
        "route53resolver:firewall-domain-list",
        &["AWS::Route53Resolver::FirewallDomainList"],
    ),
    entry(
        "route53resolver:firewall-rule-group",
        &["AWS::Route53Resolver::FirewallRuleGroup"],
    ),
    entry(
        "route53resolver:firewall-rule-group-association",
        &["AWS::Route53Resolver::FirewallRuleGroupAssociation"],
    ),
    entry(
        "route53resolver:resolver-endpoint",
        &["AWS::Route53Resolver::ResolverEndpoint"],
    ),
    entry(
        "route53resolver:resolver-query-log-config",
        &["AWS::Route53Resolver::ResolverQueryLoggingConfig"],
    ),
    entry(
        "route53resolver:resolver-query-log-config-association",
        &["AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation"],
    ),
    entry(
        "route53resolver:resolver-rule",
        &["AWS::Route53Resolver::ResolverRule"],
    ),
    entry(
        "route53resolver:resolver-rule-association",
        &["AWS::Route53Resolver::ResolverRuleAssociation"],
    ),
    entry("rum:appmonitor", &["AWS::RUM::AppMonitor"]),
    entry("s3:accesspoint", &["AWS::S3::AccessPoint"]),
    entry("s3:bucket", &["AWS::S3::Bucket"]),
    entry("s3:storage-lens", &["AWS::S3::StorageLens"]),
    entry("s3:storage-lens-group", &["AWS::S3::StorageLensGroup"]),
    entry("s3express:bucket", &["AWS::S3Express::DirectoryBucket"]),
    entry("s3tables:bucket", &["AWS::S3Tables::TableBucket"]),
    entry(
        "sagemaker:app-image-config",
        &["AWS::SageMaker::AppImageConfig"],
    ),
    entry("sagemaker:cluster", &["AWS::SageMaker::Cluster"]),
    entry(
        "sagemaker:code-repository",
        &["AWS::SageMaker::CodeRepository"],
    ),
    entry(
        "sagemaker:data-quality-job-definition",
        &["AWS::SageMaker::DataQualityJobDefinition"],
    ),
    entry("sagemaker:device-fleet", &["AWS::SageMaker::DeviceFleet"]),
    entry("sagemaker:domain", &["AWS::SageMaker::Domain"]),
    entry("sagemaker:endpoint", &["AWS::SageMaker::Endpoint"]),
    entry(
        "sagemaker:endpoint-config",
        &["AWS::SageMaker::EndpointConfig"],
    ),
    entry("sagemaker:feature-group", &["AWS::SageMaker::FeatureGroup"]),
    entry(
        "sagemaker:flow-definition",
        &["AWS::SageMaker::FlowDefinition"],
    ),
    entry("sagemaker:image", &["AWS::SageMaker::Image"]),
    entry("sagemaker:image-version", &["AWS::SageMaker::ImageVersion"]),
    entry(
        "sagemaker:inference-experiment",
        &["AWS::SageMaker::InferenceExperiment"],
    ),
    entry(
        "sagemaker:mlflow-tracking-server",
        &["AWS::SageMaker::MlflowTrackingServer"],
    ),
    entry("sagemaker:model", &["AWS::SageMaker::Model"]),
    entry(
        "sagemaker:model-bias-job-definition",
        &["AWS::SageMaker::ModelBiasJobDefinition"],
    ),
    entry("sagemaker:model-card", &["AWS::SageMaker::ModelCard"]),
    entry(
        "sagemaker:model-explainability-job-definition",
        &["AWS::SageMaker::ModelExplainabilityJobDefinition"],
    ),
    entry("sagemaker:model-package", &["AWS::SageMaker::ModelPackage"]),
    entry(
        "sagemaker:model-package-group",
        &["AWS::SageMaker::ModelPackageGroup"],
    ),
    entry(
        "sagemaker:model-quality-job-definition",
        &["AWS::SageMaker::ModelQualityJobDefinition"],
    ),
    entry(
        "sagemaker:monitoring-schedule",
        &["AWS::SageMaker::MonitoringSchedule"],
    ),
    entry(
        "sagemaker:notebook-instance",
        &["AWS::SageMaker::NotebookInstance"],
    ),
    entry(
        "sagemaker:notebook-instance-lifecycle-config",
        &["AWS::SageMaker::NotebookInstanceLifecycleConfig"],
    ),
    entry("sagemaker:pipeline", &["AWS::SageMaker::Pipeline"]),
    entry("sagemaker:project", &["AWS::SageMaker::Project"]),
    entry("sagemaker:space", &["AWS::SageMaker::Space"]),
    entry(
        "sagemaker:studio-lifecycle-config",
        &["AWS::SageMaker::StudioLifecycleConfig"],
    ),
    entry("sagemaker:user-profile", &["AWS::SageMaker::UserProfile"]),
    entry("sagemaker:workteam", &["AWS::SageMaker::Workteam"]),
    entry("scheduler:schedule", &["AWS::Scheduler::Schedule"]),
    entry("scheduler:schedule-group", &["AWS::Scheduler::ScheduleGroup"]),
    entry("schemas:discoverer", &["AWS::EventSchemas::Discoverer"]),
    entry("schemas:registry", &["AWS::EventSchemas::Registry"]),
    entry("schemas:schema", &["AWS::EventSchemas::Schema"]),
    entry("secretsmanager:secret", &["AWS::SecretsManager::Secret"]),
    entry(
        "securityhub:automation-rule",
        &["AWS::SecurityHub::AutomationRule"],
    ),
    entry("securityhub:hub", &["AWS::SecurityHub::Hub"]),
    entry("servicecatalog:portfolio", &["AWS::ServiceCatalog::Portfolio"]),
    entry(
        "servicediscovery:namespace",
        &[
            "AWS::ServiceDiscovery::HttpNamespace",
            "AWS::ServiceDiscovery::PrivateDnsNamespace",
            "AWS::ServiceDiscovery::PublicDnsNamespace",
        ],
    ),
    entry("servicediscovery:service", &["AWS::ServiceDiscovery::Service"]),
    entry("ses:configuration-set", &["AWS::SES::ConfigurationSet"]),
    entry("ses:contact-list", &["AWS::SES::ContactList"]),
    entry("ses:dedicated-ip-pool", &["AWS::SES::DedicatedIpPool"]),
    entry("ses:identity", &["AWS::SES::EmailIdentity"]),
    entry("ses:template", &["AWS::SES::Template"]),
    entry("shield:protection", &["AWS::Shield::Protection"]),
    entry("signer:signing-profile", &["AWS::Signer::SigningProfile"]),
    entry(
        "simspaceweaver:simulation",
        &["AWS::SimSpaceWeaver::Simulation"],
    ),
    entry("sns:topic", &["AWS::SNS::Topic"]),
    entry("sqs:queue", &["AWS::SQS::Queue"]),
    entry("ssm-contacts:contact", &["AWS::SSMContacts::Contact"]),
    entry(
        "ssm-contacts:contactchannel",
        &["AWS::SSMContacts::ContactChannel"],
    ),
    entry("ssm-contacts:rotation", &["AWS::SSMContacts::Rotation"]),
    entry(
        "ssm-incidents:response-plan",
        &["AWS::SSMIncidents::ResponsePlan"],
    ),
    entry("ssm:association", &["AWS::SSM::Association"]),
    entry("ssm:document", &["AWS::SSM::Document"]),
    entry("ssm:maintenancewindow", &["AWS::SSM::MaintenanceWindow"]),
    entry("ssm:parameter", &["AWS::SSM::Parameter"]),
    entry("ssm:patchbaseline", &["AWS::SSM::PatchBaseline"]),
    entry("ssm:resource-data-sync", &["AWS::SSM::ResourceDataSync"]),
    entry("states:activity", &["AWS::StepFunctions::Activity"]),
    entry("states:stateMachine", &["AWS::StepFunctions::StateMachine"]),
    entry("synthetics:canary", &["AWS::Synthetics::Canary"]),
    entry("synthetics:group", &["AWS::Synthetics::Group"]),
    entry("timestream:database", &["AWS::Timestream::Database"]),
    entry("timestream:table", &["AWS::Timestream::Table"]),
    entry("transfer:agreement", &["AWS::Transfer::Agreement"]),
    entry("transfer:certificate", &["AWS::Transfer::Certificate"]),
    entry("transfer:connector", &["AWS::Transfer::Connector"]),
    entry("transfer:profile", &["AWS::Transfer::Profile"]),
    entry("transfer:server", &["AWS::Transfer::Server"]),
    entry("transfer:user", &["AWS::Transfer::User"]),
    entry("transfer:workflow", &["AWS::Transfer::Workflow"]),
    entry(
        "verifiedpermissions:policy-store",
        &["AWS::VerifiedPermissions::PolicyStore"],
    ),
    entry("voiceid:domain", &["AWS::VoiceID::Domain"]),
    entry(
        "vpc-lattice:resourceconfiguration",
        &["AWS::VpcLattice::ResourceConfiguration"],
    ),
    entry(
        "vpc-lattice:resourcegateway",
        &["AWS::VpcLattice::ResourceGateway"],
    ),
    entry("vpc-lattice:service", &["AWS::VpcLattice::Service"]),
    // A listener answers on the service it belongs to, and a rule on that listener, so each
    // carries the whole path its ARN spells.
    entry(
        "vpc-lattice:service/listener",
        &["AWS::VpcLattice::Listener"],
    ),
    entry(
        "vpc-lattice:service/listener/rule",
        &["AWS::VpcLattice::Rule"],
    ),
    entry(
        "vpc-lattice:servicenetwork",
        &["AWS::VpcLattice::ServiceNetwork"],
    ),
    entry("vpc-lattice:targetgroup", &["AWS::VpcLattice::TargetGroup"]),
    entry("wafv2:ipset", &["AWS::WAFv2::IPSet"]),
    entry("wafv2:regexpatternset", &["AWS::WAFv2::RegexPatternSet"]),
    entry("wafv2:rulegroup", &["AWS::WAFv2::RuleGroup"]),
    entry("wafv2:webacl", &["AWS::WAFv2::WebACL"]),
    entry("wellarchitected:workload", &["AWS::WellArchitected::Workload"]),
    entry("wisdom:assistant", &["AWS::Wisdom::Assistant"]),
    entry("wisdom:knowledge-base", &["AWS::Wisdom::KnowledgeBase"]),
    entry("workspaces-web:portal", &["AWS::WorkSpacesWeb::Portal"]),
    entry(
        "workspaces:connectionalias",
        &["AWS::WorkSpaces::ConnectionAlias"],
    ),
    entry("workspaces:workspace", &["AWS::WorkSpaces::Workspace"]),
    entry("xray:group", &["AWS::XRay::Group"]),
    entry("xray:sampling-rule", &["AWS::XRay::SamplingRule"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A supported type is published under the WHOLE path its ARN spells, carries exactly the
    /// CloudFormation identifiers the service registers for it, and the catalogue's membership
    /// is the published set in both directions — a row for every identifier the service
    /// publishes and for no other.
    ///
    /// The rows span the forms the rule generalises over rather than the identifiers one
    /// divergence named: a child one segment under its parent, a child two segments down whose
    /// parent is itself a child, a child published where its PARENT is not, an abbreviated type
    /// segment, a type covering two CloudFormation identifiers, and a CloudFormation service
    /// name that differs from the Resource Explorer namespace — including rows no issue cited
    /// (`dms:subgrp`, `kendra:index/faq`, `backup:backup-vault`).
    #[test]
    fn a_published_type_is_its_whole_arn_path_with_every_cloudformation_identifier() {
        // (the published identifier, every CloudFormation identifier registered for that type)
        let published: &[(&str, &[&str])] = &[
            ("cassandra:keyspace", &["AWS::Cassandra::Keyspace"]),
            ("cassandra:keyspace/table", &["AWS::Cassandra::Table"]),
            (
                "cassandra:keyspace/table/stream",
                &["AWS::Cassandra::Stream"],
            ),
            (
                "chime:media-insights-pipeline-configuration",
                &["AWS::Chime::MediaInsightsPipelineConfiguration"],
            ),
            (
                "chime:media-pipeline-kinesis-video-stream-pool",
                &["AWS::Chime::MediaPipelineKinesisVideoStreamPool"],
            ),
            ("chime:sma", &["AWS::Chime::SipMediaApplication"]),
            ("chime:vc", &["AWS::Chime::VoiceConnector"]),
            (
                "cleanrooms-ml:training-dataset",
                &["AWS::CleanRoomsML::TrainingDataset"],
            ),
            (
                "cleanrooms:membership/privacybudgettemplate",
                &["AWS::CleanRooms::PrivacyBudgetTemplate"],
            ),
            // The same forms on rows no divergence named.
            ("kendra:index/faq", &["AWS::Kendra::Faq"]),
            ("dms:subgrp", &["AWS::DMS::ReplicationSubnetGroup"]),
            (
                "backup:backup-vault",
                &[
                    "AWS::Backup::LogicallyAirGappedBackupVault",
                    "AWS::Backup::BackupVault",
                ],
            ),
        ];
        for (resource_type, cfn_resource_types) in published {
            let case = resource_type;
            let rows: Vec<&CatalogueEntry> = CATALOGUE
                .iter()
                .filter(|row| row.resource_type == *resource_type)
                .collect();
            assert_eq!(
                rows.len(),
                1,
                "case {case:?}: expected this supported type to be published exactly once, got \
                 {} rows",
                rows.len()
            );
            assert_eq!(
                rows[0].cfn_resource_types, *cfn_resource_types,
                "case {case:?}: expected every CloudFormation identifier registered for this \
                 type, got {:?}",
                rows[0].cfn_resource_types
            );
        }

        // The other direction of the same rule: an identifier the service's own answer does not
        // carry has NO row, whatever CloudFormation models for it — the flat spelling of a type
        // published under its whole ARN path, and types of namespaces whose other rows are
        // published.
        for absent in [
            "cassandra:table",
            "cassandra:type",
            "ce:costcategory",
            "cleanrooms:membership",
            "appflow:connectorprofile",
            "appmesh:mesh",
            "appmesh:mesh/virtualNode",
            "apprunner:observabilityconfiguration",
            "aps:scraper",
            "athena:capacity-reservation",
            "autoscaling:launchConfiguration",
            "b2bi:partnership",
            "backup:backup-vault/recovery-point",
            "backup:framework",
            "backup:restore-testing-plan",
        ] {
            let case = absent;
            assert!(
                !CATALOGUE.iter().any(|row| row.resource_type == absent),
                "case {case:?}: expected no row for an identifier the service does not publish, \
                 got one at index {:?}",
                CATALOGUE
                    .iter()
                    .position(|row| row.resource_type == absent)
            );
        }
    }

    /// The published order is part of the answer: ascending by `ResourceType`, each
    /// identifier listed once.
    #[test]
    fn the_catalogue_is_sorted_and_has_no_duplicate_resource_type() {
        for pair in CATALOGUE.windows(2) {
            assert!(
                pair[0].resource_type < pair[1].resource_type,
                "case {:?} then {:?}: the catalogue is ascending by ResourceType with no \
                 duplicates",
                pair[0].resource_type,
                pair[1].resource_type
            );
        }
        assert!(
            is_sorted(CATALOGUE),
            "the sorted invariant must agree with the rows as written"
        );
    }

    /// Every row is a `<service>:<type>` identifier whose first segment is the `Service`
    /// the row publishes, and every CloudFormation identifier it carries is an
    /// `AWS::<Service>::<Type>` name.
    #[test]
    fn every_row_is_well_formed() {
        for row in CATALOGUE {
            let case = row.resource_type;
            let (service, kind) = case
                .split_once(':')
                .unwrap_or_else(|| panic!("case {case:?}: a ResourceType is <service>:<type>"));
            assert!(
                !service.is_empty() && !kind.is_empty(),
                "case {case:?}: both segments of a ResourceType carry text"
            );
            assert_eq!(
                row.service(),
                service,
                "case {case:?}: Service is the identifier's first segment"
            );
            for cfn in row.cfn_resource_types {
                assert!(
                    cfn.starts_with("AWS::") && cfn.split("::").count() == 3,
                    "case {case:?}: {cfn:?} is not an AWS::<Service>::<Type> identifier"
                );
            }
        }
    }

    /// The catalogue is service-wide, so it is a SUPERSET of the far smaller set of
    /// types a Region's index in this emulator reports resources for.
    #[test]
    fn the_catalogue_covers_every_type_this_emulators_index_can_hold() {
        for indexed in super::super::owners::INDEXED_TYPES {
            let case = indexed.resource_type;
            let published = CATALOGUE
                .iter()
                .find(|row| row.resource_type == case)
                .unwrap_or_else(|| panic!("case {case:?}: an indexed type must be published"));
            assert!(
                published
                    .cfn_resource_types
                    .contains(&indexed.cfn_resource_type),
                "case {case:?}: expected the catalogue to carry {:?}, got {:?}",
                indexed.cfn_resource_type,
                published.cfn_resource_types
            );
        }
    }
}
