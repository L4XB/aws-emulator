// SPDX-License-Identifier: CC0-1.0

//! WHICH AWS services have a service-linked role, and what each one's role is called.
//!
//! The catalog `CreateServiceLinkedRole` resolves a request's `AWSServiceName` against,
//! and the inverse lookup every read of such a role resolves a name through. It lives in
//! its own module because it is DATA — one row per service principal — that grows as the
//! emulator meets more services, while the state it serves does not.

#[allow(unused_imports)]
use super::*;

/// The role name AWS PUBLISHES for a service principal's service-linked role.
///
/// The service-provided prefix is [`SERVICE_LINKED_ROLE_NAME_PREFIX`] followed by
/// the service's own AWS-assigned label, and that label is NOT the first label of
/// the principal and is not derivable from it: `ssm-sap.amazonaws.com` links
/// `AWSServiceRoleForAWSSSMForSAP`, `migrationhub-strategy.amazonaws.com` links
/// `AWSServiceRoleForMigrationHubStrategy`, `ops.apigateway.amazonaws.com` links
/// `AWSServiceRoleForAPIGateway`, `replication.cassandra.amazonaws.com` links
/// `AWSServiceRoleForKeyspacesReplication`, and each Application Auto Scaling
/// principal links a name suffixed with the resource type it scales. No part of the
/// IAM model carries that label — `CreateServiceLinkedRole$CustomSuffix`'s
/// documentation only says a suffix "is combined with the service-provided prefix to
/// form the complete role name" — so the published names are listed here, and a
/// principal this list does not name is one no service has registered a
/// service-linked role under: `CreateServiceLinkedRole` refuses it rather than
/// inventing a name AWS publishes for nothing.
///
/// This is therefore the REGISTRY of the services that have a service-linked role as
/// well as the table of what each is called: the two are one fact, and the create
/// resolves both from here.
///
/// It is also, deliberately, a PARTIAL mirror of what AWS publishes — the services this
/// emulator has met, each with the name its own documentation gives. So a legitimate
/// service principal this table does not carry yet is refused where AWS would mint, and
/// that refusal is a MISSING ROW rather than modelled behaviour: the fix is to add the
/// row, with the name that service's "Using service-linked roles for <service>" page
/// publishes, in its sorted place — never to let the create invent a name for it.
///
/// This is also the catalog of the roles the OWNING SERVICE keeps provisioned in
/// the account ([`service_provisioned_role`]), which is why it lives beside the
/// state rather than in one handler: the create and the read resolve one table.
///
/// Source: the "Using service-linked roles for <service>" page of each service's own
/// user guide, which names the role that service creates; AWS's "Amazon Web Services
/// services that work with IAM" table links them all. Rows marked `[model]` are
/// additionally corroborated by the documentation a Smithy model in THIS repository
/// carries, quoted in the named handler.
///
/// Sorted by principal, which is also the lookup key
/// ([`published_service_linked_role_name`]).
pub const PUBLISHED_SERVICE_LINKED_ROLE_NAMES: &[(&str, &str)] = &[
    ("access-analyzer.amazonaws.com", "AWSServiceRoleForAccessAnalyzer"),
    // [model] service-com-amazonaws-applicationsignals-applicationsignals
    // `src/ops/start_discovery.rs`: "creating the
    // AWSServiceRoleForCloudWatchApplicationSignals service-linked role".
    (
        "application-signals.amazonaws.com",
        "AWSServiceRoleForCloudWatchApplicationSignals",
    ),
    // AWS App Runner: "Using service-linked roles for App Runner" names the role the
    // service creates to manage a caller's services on its behalf, AWSServiceRoleForAppRunner
    // — the service's own two-word name in mixed case, which the principal's single
    // all-lower-case label (`apprunner`) is no transformation of.
    ("apprunner.amazonaws.com", "AWSServiceRoleForAppRunner"),
    // [model] service-com-amazonaws-autoscaling-autoscaling-2011-01-01
    // `src/ops/create_auto_scaling_group.rs`: "service-linked role named
    // AWSServiceRoleForAutoScaling".
    (
        "appstream.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_AppStreamFleet",
    ),
    ("autoscaling.amazonaws.com", "AWSServiceRoleForAutoScaling"),
    ("backup.amazonaws.com", "AWSServiceRoleForBackup"),
    // [model] service-com-amazonaws-batch-awsbatchv20160810
    // `src/ops/update_compute_environment.rs`: "the AWSServiceRoleForBatch
    // service-linked role".
    ("batch.amazonaws.com", "AWSServiceRoleForBatch"),
    // Amazon Braket: "Using service-linked roles for Amazon Braket" names the role the
    // service creates to run quantum tasks and hybrid jobs on a caller's behalf,
    // AWSServiceRoleForAmazonBraket — the service's own name in mixed case behind the
    // prefix, which the principal's single label (`braket`) is no transformation of.
    ("braket.amazonaws.com", "AWSServiceRoleForAmazonBraket"),
    (
        "cassandra.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_CassandraTable",
    ),
    ("cloudtrail.amazonaws.com", "AWSServiceRoleForCloudTrail"),
    // AWS CodeStar Notifications' own "Using service-linked roles for AWS CodeStar
    // Notifications" page names the role it creates to publish notifications to a
    // rule's targets: AWSServiceRoleForCodeStarNotifications, for the principal
    // codestar-notifications.amazonaws.com. Without the row the derived fallback name
    // is not the one AWS publishes, so a client that creates the role and then reads
    // it back under the published name never converges.
    (
        "codestar-notifications.amazonaws.com",
        "AWSServiceRoleForCodeStarNotifications",
    ),
    (
        "comprehend.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_ComprehendEndpoint",
    ),
    // AWS Compute Optimizer: the hyphen of the principal's label is not in the role
    // AWS names in "Using service-linked roles for AWS Compute Optimizer",
    // AWSServiceRoleForComputeOptimizer.
    ("compute-optimizer.amazonaws.com", "AWSServiceRoleForComputeOptimizer"),
    // [model] service-com-amazonaws-configservice-starlingdoveservice
    // `src/ops/put_conformance_pack.rs`: "this API uses the
    // AWSServiceRoleForConfigConforms service-linked role in your account" — AWS Config's
    // conformance-pack FEATURE, reached through its own principal
    // (`config-conforms`), whose role is named for the feature rather than for the
    // service's `config` label.
    ("config-conforms.amazonaws.com", "AWSServiceRoleForConfigConforms"),
    // [model] service-com-amazonaws-configservice-starlingdoveservice
    // `src/ops/put_organization_config_rule.rs`: "creates a service-linked role
    // AWSServiceRoleForConfigMultiAccountSetup in the management or delegated
    // administrator account" — the organization-wide feature's own principal.
    (
        "config-multiaccountsetup.amazonaws.com",
        "AWSServiceRoleForConfigMultiAccountSetup",
    ),
    // [model] service-com-amazonaws-configservice-starlingdoveservice
    // `src/ops/put_service_linked_configuration_recorder.rs`: "creates a
    // service-linked role AWSServiceRoleForConfig in your account".
    ("config.amazonaws.com", "AWSServiceRoleForConfig"),
    // [model] service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice
    // `src/state.rs`:
    // `role/aws-service-role/connect-campaigns.amazonaws.com/AWSServiceRoleForAmazonConnectCampaigns`
    // — the role Amazon Connect outbound campaigns links to itself, whose name carries
    // the service's name in mixed case with the hyphen of its principal's label gone.
    (
        "connect-campaigns.amazonaws.com",
        "AWSServiceRoleForAmazonConnectCampaigns",
    ),
    // [model] service-com-amazonaws-costoptimizationhub-costoptimizationhubservice
    // `src/ops/update_enrollment_status.rs`: "when you opt in, Cost Optimization Hub
    // automatically creates a service-linked role in your account to access its data" —
    // the role that opt-in establishes, which "Using service-linked roles for Cost
    // Optimization Hub" names AWSServiceRoleForCostOptimizationHub: the service's own
    // three-word name in mixed case, which the hyphenated label of its principal
    // (`cost-optimization-hub`) is no transformation of, so the derived fallback names
    // no role AWS publishes.
    (
        "cost-optimization-hub.amazonaws.com",
        "AWSServiceRoleForCostOptimizationHub",
    ),
    (
        "custom-resource.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_CustomResource",
    ),
    // Application Auto Scaling publishes one role per scaled service, named
    // `AWSServiceRoleForApplicationAutoScaling_<resource type>` — the suffixes this
    // repository already lists in
    // service-com-amazonaws-applicationautoscaling-anyscalefrontendservice
    // `src/state.rs` (`SERVICE_LINKED_ROLE_SUFFIXES`), one per namespace that service
    // scales. EVERY one of those namespaces has a row here, under its own principal
    // `<namespace>.application-autoscaling.amazonaws.com`: the resource-type suffix is
    // no transformation of the namespace (`ec2` names `EC2SpotFleetRequest`,
    // `elasticmapreduce` names `EMRInstanceGroup`), so the derived fallback names none
    // of them.
    (
        "dynamodb.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_DynamoDBTable",
    ),
    (
        "ec2.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_EC2SpotFleetRequest",
    ),
    ("ec2fleet.amazonaws.com", "AWSServiceRoleForEC2Fleet"),
    // [model] service-com-amazonaws-ecs-amazonec2containerservicev20141113
    // `src/state.rs`: `role/aws-service-role/ecs.amazonaws.com/AWSServiceRoleForECS`.
    ("ecs.amazonaws.com", "AWSServiceRoleForECS"),
    (
        "ecs.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_ECSService",
    ),
    ("eks-fargate.amazonaws.com", "AWSServiceRoleForAmazonEKSForFargate"),
    ("eks-nodegroup.amazonaws.com", "AWSServiceRoleForAmazonEKSNodegroup"),
    ("eks.amazonaws.com", "AWSServiceRoleForAmazonEKS"),
    ("elasticache.amazonaws.com", "AWSServiceRoleForElastiCache"),
    (
        "elasticache.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_ElastiCacheRG",
    ),
    ("elasticbeanstalk.amazonaws.com", "AWSServiceRoleForElasticBeanstalk"),
    // Amazon EFS: "Using service-linked roles for Amazon EFS" names
    // AWSServiceRoleForAmazonElasticFileSystem, the role the service creates to reach the
    // network interfaces and backups a file system needs — the service's full name in mixed
    // case behind an `Amazon` prefix, which its `elasticfilesystem` endpoint label is no
    // transformation of.
    (
        "elasticfilesystem.amazonaws.com",
        "AWSServiceRoleForAmazonElasticFileSystem",
    ),
    (
        "elasticloadbalancing.amazonaws.com",
        "AWSServiceRoleForElasticLoadBalancing",
    ),
    (
        "elasticmapreduce.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_EMRInstanceGroup",
    ),
    // Amazon OpenSearch Service answers to BOTH of its principals — `es.amazonaws.com`,
    // the one its Elasticsearch-era endpoint prefix carries, and
    // `opensearchservice.amazonaws.com` below — and each links a role of its own:
    // "Using service-linked roles for Amazon OpenSearch Service" names
    // AWSServiceRoleForAmazonElasticsearchService for the former, the role a domain
    // reached through the legacy principal places in a VPC, and
    // AWSServiceRoleForAmazonOpenSearchService for the latter.
    ("es.amazonaws.com", "AWSServiceRoleForAmazonElasticsearchService"),
    // [model] service-com-amazonaws-fms-awsfms-20180101
    // `src/ops/put_notification_channel.rs`: "a role other than the
    // AWSServiceRoleForFMS".
    ("fms.amazonaws.com", "AWSServiceRoleForFMS"),
    ("globalaccelerator.amazonaws.com", "AWSServiceRoleForGlobalAccelerator"),
    ("guardduty.amazonaws.com", "AWSServiceRoleForAmazonGuardDuty"),
    // [model] service-com-amazonaws-imagebuilder-imagebuilder
    // `src/state/image_build_run.rs`: `CreateImage$executionRole` — "Image Builder uses
    // the Image Builder service-linked role in your account, and creates it if it doesn't
    // exist" — filed under `role/aws-service-role/imagebuilder.amazonaws.com/` as
    // AWSServiceRoleForImageBuilder.
    ("imagebuilder.amazonaws.com", "AWSServiceRoleForImageBuilder"),
    // Amazon Inspector: the service's current API generation is reached through the
    // principal `inspector2.amazonaws.com`, and "Using service-linked roles for Amazon
    // Inspector" names the role that generation creates to scan an account's workloads,
    // AWSServiceRoleForAmazonInspector2 — the generation's digit kept, behind an `Amazon`
    // prefix the principal carries nothing of.
    ("inspector2.amazonaws.com", "AWSServiceRoleForAmazonInspector2"),
    // [model] service-com-amazonaws-iottwinmaker-awsiottwinmaker `src/state.rs`:
    // `role/aws-service-role/iottwinmaker.amazonaws.com/AWSServiceRoleForIoTTwinMaker` —
    // a name whose capitalisation (`IoTTwinMaker`) the principal's single label carries
    // nothing of.
    ("iottwinmaker.amazonaws.com", "AWSServiceRoleForIoTTwinMaker"),
    // Amazon MSK: "Using service-linked roles for Amazon MSK" names AWSServiceRoleForKafka,
    // the role the service creates to place a cluster's brokers in a caller's VPC — named
    // for the engine behind the service's own `kafka` principal rather than for the service.
    ("kafka.amazonaws.com", "AWSServiceRoleForKafka"),
    (
        "kafka.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_KafkaCluster",
    ),
    // [model] service-com-amazonaws-lakeformation-awslakeformation
    // `src/ops/register_resource.rs`: "choose the
    // AWSServiceRoleForLakeFormationDataAccess".
    (
        "lakeformation.amazonaws.com",
        "AWSServiceRoleForLakeFormationDataAccess",
    ),
    (
        "lambda.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_LambdaConcurrency",
    ),
    ("lex.amazonaws.com", "AWSServiceRoleForLexBots"),
    // AWS License Manager and its two subscription features, each reached through its own
    // principal and each linking a role AWS names for the FEATURE rather than for the
    // principal's label, which carries the hyphenated endpoint spelling: "Using
    // service-linked roles for License Manager" names
    // AWSServiceRoleForAWSLicenseManagerRole for the service itself, and the
    // Linux-subscriptions and user-based-subscriptions pages name the roles those
    // features create to discover subscriptions and to associate users.
    (
        "license-manager-linux-subscriptions.amazonaws.com",
        "AWSServiceRoleForAWSLicenseManagerLinuxSubscriptions",
    ),
    (
        "license-manager-user-subscriptions.amazonaws.com",
        "AWSServiceRoleForAWSLicenseManagerUserSubscriptions",
    ),
    ("license-manager.amazonaws.com", "AWSServiceRoleForAWSLicenseManagerRole"),
    // Amazon Lightsail: "Using service-linked roles for Amazon Lightsail" names the role
    // the service creates to reach the resources it manages on a caller's behalf,
    // AWSServiceRoleForLightsail. A client that provisions Lightsail the way AWS documents
    // establishes this role first, so the create has to be served under this name.
    ("lightsail.amazonaws.com", "AWSServiceRoleForLightsail"),
    ("macie.amazonaws.com", "AWSServiceRoleForAmazonMacie"),
    // The Amazon Chime SDK's media-pipeline feature, whose principal carries the feature
    // ahead of the service (`mediapipelines.chime`): "Using service-linked roles for the
    // Amazon Chime SDK" names AWSServiceRoleForAmazonChimeSDKMediaPipelines, the role
    // media pipelines and Kinesis Video Stream pools are created through.
    (
        "mediapipelines.chime.amazonaws.com",
        "AWSServiceRoleForAmazonChimeSDKMediaPipelines",
    ),
    // Amazon MemoryDB: "Using service-linked roles for MemoryDB" names
    // AWSServiceRoleForMemoryDB, the role the service creates to publish a cluster's metrics
    // and to reach the subnets it runs in — the service's own capitalisation (`MemoryDB`),
    // which the principal's single all-lower-case label is no transformation of.
    ("memorydb.amazonaws.com", "AWSServiceRoleForMemoryDB"),
    // [model] service-com-amazonaws-mgn-applicationmigrationservice
    // `src/state/account_initialization.rs`: an account initialization establishes
    // this service's own service-linked role for the principal `mgn.amazonaws.com`
    // before it will serve, which is the prerequisite "Using service-linked roles for
    // Application Migration Service" names AWSServiceRoleForApplicationMigrationService
    // — the service's own NAME in mixed case, which its `mgn` endpoint label is no
    // transformation of.
    (
        "mgn.amazonaws.com",
        "AWSServiceRoleForApplicationMigrationService",
    ),
    // The AWS Migration Hub family. Each of these services is reached through a
    // HYPHENATED endpoint label (`migrationhub-orchestrator`,
    // `migrationhub-strategy` — the `cloudTrailEventSource` their own Smithy models
    // in this repository carry), while the label AWS assigns the role is the
    // service's NAME in mixed case with the hyphen gone, which no transformation of
    // the principal produces: "Using service-linked roles for AWS Migration Hub
    // Orchestrator" names AWSServiceRoleForMigrationHubOrchestrator and "Using
    // service-linked roles for Strategy Recommendations" names
    // AWSServiceRoleForMigrationHubStrategy — the role Strategy Recommendations
    // requires in the account before it will run an import or an assessment, and so
    // the name a client reads back as that prerequisite.
    (
        "migrationhub-orchestrator.amazonaws.com",
        "AWSServiceRoleForMigrationHubOrchestrator",
    ),
    (
        "migrationhub-strategy.amazonaws.com",
        "AWSServiceRoleForMigrationHubStrategy",
    ),
    (
        "neptune.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_NeptuneCluster",
    ),
    // Amazon CloudWatch Network Monitor: "Using service-linked roles for Amazon CloudWatch
    // Network Monitor" names the role the service creates to publish a monitor's probe
    // metrics and to reach the VPC subnets a probe measures,
    // AWSServiceRoleForNetworkMonitor — the feature's own name in mixed case, which the
    // principal's single all-lower-case label (`networkmonitor`) is no transformation of.
    // A client that bootstraps the service the way AWS documents establishes this role
    // before its first monitor, so the create has to be served under this name.
    ("networkmonitor.amazonaws.com", "AWSServiceRoleForNetworkMonitor"),
    // Amazon OpenSearch Serverless: its role is assumed through a principal that carries
    // the feature ahead of the service's API label (`observability.aoss`), and "Using
    // service-linked roles for Amazon OpenSearch Serverless" names the role the service
    // creates for a collection, AWSServiceRoleForAmazonOpenSearchServerless.
    (
        "observability.aoss.amazonaws.com",
        "AWSServiceRoleForAmazonOpenSearchServerless",
    ),
    // Amazon CloudWatch Observability Admin, which links one role for the service and a
    // second, SUFFIXED one for its telemetry-enablement feature (below) — the two
    // principals this repository's own Config surface already carries
    // (service-com-amazonaws-configservice-starlingdoveservice `src/state.rs`, the
    // principals a service-linked configuration recorder is created for).
    ("observabilityadmin.amazonaws.com", "AWSServiceRoleForObservabilityAdmin"),
    (
        "opensearchservice.amazonaws.com",
        "AWSServiceRoleForAmazonOpenSearchService",
    ),
    ("ops.apigateway.amazonaws.com", "AWSServiceRoleForAPIGateway"),
    ("organizations.amazonaws.com", "AWSServiceRoleForOrganizations"),
    // [model] service-com-amazonaws-ram-amazonresourcesharing
    // `src/ops/enable_sharing_with_aws_organization.rs`: "creates a service-linked role
    // called AWSServiceRoleForResourceAccessManager" — the role AWS Resource Access
    // Manager links to itself, named for the service in full rather than for its `ram`
    // endpoint label.
    ("ram.amazonaws.com", "AWSServiceRoleForResourceAccessManager"),
    ("rds.amazonaws.com", "AWSServiceRoleForRDS"),
    (
        "rds.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_RDSCluster",
    ),
    // Amazon Redshift: "Using service-linked roles for Amazon Redshift" names
    // AWSServiceRoleForRedshift, the role the service creates to reach the VPC resources a
    // cluster needs.
    ("redshift.amazonaws.com", "AWSServiceRoleForRedshift"),
    // The target role in the AWS-managed ConfigConformsServiceRolePolicy.
    // https://docs.aws.amazon.com/aws-managed-policy/latest/reference/ConfigConformsServiceRolePolicy.html
    (
        "remediation.config.amazonaws.com",
        "AWSServiceRoleForConfigRemediation",
    ),
    // [model] service-com-amazonaws-keyspaces-keyspacesservice
    // `src/ops/update_keyspace.rs`:
    // `role/aws-service-role/replication.cassandra.amazonaws.com/AWSServiceRoleForKeyspacesReplication`.
    (
        "replication.cassandra.amazonaws.com",
        "AWSServiceRoleForKeyspacesReplication",
    ),
    // [model] service-com-amazonaws-dynamodb-dynamodb-20120810
    // `src/state/auto_scaling.rs`: the role that carries a global table's replication,
    // `AWSServiceRoleForDynamoDBReplication` — assumed through the REPLICATION feature's
    // own principal (`replication.dynamodb`), not through the service's `dynamodb` label,
    // and named for the feature.
    (
        "replication.dynamodb.amazonaws.com",
        "AWSServiceRoleForDynamoDBReplication",
    ),
    // AWS Lambda's REPLICATOR, the feature that copies a Lambda@Edge function to the
    // Regions a CloudFront distribution serves from: it is reached through its own
    // principal (`replicator.lambda`), and "Using service-linked roles for Lambda" names
    // the role it links AWSServiceRoleForLambdaReplicator — named for the feature, which
    // the principal's `lambda` label is no transformation of. A client that publishes a
    // Lambda@Edge function meets this role, so the create has to be served under this name.
    (
        "replicator.lambda.amazonaws.com",
        "AWSServiceRoleForLambdaReplicator",
    ),
    // AWS Backup Audit Manager: reporting is a FEATURE of AWS Backup with its own
    // principal, and the role it links is named for the feature
    // (`...ForBackupReports`), not for the principal's first label (`reports`) —
    // "Using service-linked roles for AWS Backup" names
    // `AWSServiceRoleForBackupReports` as the role AWS Backup creates to run report
    // jobs, which is the name a client that provisions Backup reporting reads back.
    ("reports.backup.amazonaws.com", "AWSServiceRoleForBackupReports"),
    // AWS Resource Explorer: the principal carries the service's API VERSION
    // (`resource-explorer-2`), which the role AWS names in "Using service-linked
    // roles for Resource Explorer" does not — AWSServiceRoleForResourceExplorer.
    ("resource-explorer-2.amazonaws.com", "AWSServiceRoleForResourceExplorer"),
    // AWS RTB Fabric (service-com-amazonaws-rtbfabric-rtbfabric in this checkout): "Using
    // service-linked roles for AWS RTB Fabric" names AWSServiceRoleForRTBFabric, the role
    // the service requires in the account before it will create a gateway — so a client
    // that follows the documented setup establishes it first and then creates its
    // requester and responder gateways. The name carries the service's own
    // capitalisation (`RTBFabric`), which the principal's single all-lower-case label
    // (`rtbfabric`) is no transformation of.
    ("rtbfabric.amazonaws.com", "AWSServiceRoleForRTBFabric"),
    (
        "sagemaker.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_SageMakerEndpoint",
    ),
    ("securityhub.amazonaws.com", "AWSServiceRoleForSecurityHub"),
    // AWS Shield Advanced: "Using service-linked roles for Shield Advanced" names
    // AWSServiceRoleForAWSShield, the role the service creates to read a protected
    // resource's configuration — the service's name behind an `AWS` prefix, which the
    // principal's single label (`shield`) carries nothing of.
    ("shield.amazonaws.com", "AWSServiceRoleForAWSShield"),
    // Amazon EC2 Spot and Spot Fleet: each role is assumed through the FEATURE's own
    // principal (`spot.amazonaws.com`, `spotfleet.amazonaws.com`), which is neither
    // the role's name nor the `ec2` endpoint prefix.
    ("spot.amazonaws.com", "AWSServiceRoleForEC2Spot"),
    ("spotfleet.amazonaws.com", "AWSServiceRoleForEC2SpotFleet"),
    // AWS Systems Manager for SAP: the role AWS SSM for SAP requires in the account
    // before it will register an application.
    ("ssm-sap.amazonaws.com", "AWSServiceRoleForAWSSSMForSAP"),
    ("ssm.amazonaws.com", "AWSServiceRoleForAmazonSSM"),
    ("sso.amazonaws.com", "AWSServiceRoleForSSO"),
    ("support.amazonaws.com", "AWSServiceRoleForSupport"),
    // AWS Support Plans, a service of its own beside AWS Support and reached through its own
    // principal: "Using service-linked roles for AWS Support Plans" names
    // AWSServiceRoleForSupportPlans, the role it creates to read the plan an account is on
    // — two words in mixed case, which the principal's single all-lower-case label
    // (`supportplans`) is no transformation of, and a DIFFERENT role from AWS Support's own
    // above.
    ("supportplans.amazonaws.com", "AWSServiceRoleForSupportPlans"),
    (
        "telemetry-enablement.observabilityadmin.amazonaws.com",
        "AWSServiceRoleForObservabilityAdmin_TelemetryEnablement",
    ),
    // [model] service-com-amazonaws-transfer-transferservice `src/ops/import_host_key.rs`:
    // a customer managed key's "key policy must allow the AWSServiceRoleForTransfer" —
    // the role AWS Transfer Family links to itself under its own `transfer` principal.
    ("transfer.amazonaws.com", "AWSServiceRoleForTransfer"),
    ("trustedadvisor.amazonaws.com", "AWSServiceRoleForTrustedAdvisor"),
    // Amazon CloudFront's VPC ORIGIN feature, reached through its own principal
    // (`vpcorigin.cloudfront`): "Using service-linked roles for CloudFront" names the role
    // it links to reach the VPC resources an origin lives in,
    // AWSServiceRoleForCloudFrontVPCOrigin — the service's own capitalisation and the
    // feature behind it, which the principal's labels are no transformation of.
    (
        "vpcorigin.cloudfront.amazonaws.com",
        "AWSServiceRoleForCloudFrontVPCOrigin",
    ),
    // Amazon WorkSpaces Instances: the role the service requires in the account before
    // it will launch an instance, so the name every client reads back as that
    // prerequisite. "Using service-linked roles for WorkSpaces Instances" names
    // AWSServiceRoleForWorkspacesInstances — the service's own two-word name in mixed
    // case, which drops the hyphen the principal's label carries, so the derived
    // fallback (first label capitalised, hyphen kept) names no role AWS publishes.
    (
        "workspaces-instances.amazonaws.com",
        "AWSServiceRoleForWorkspacesInstances",
    ),
    (
        "workspaces.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_WorkSpacesPool",
    ),
];

/// AWS's own role name for `service_principal`, when it publishes one.
///
/// Matched without regard to ASCII case: a service principal is a DNS-style name
/// (`CreateServiceLinkedRole$AWSServiceName` — "a string similar to a URL but
/// without the http:// in front"), so a differently-cased spelling addresses the
/// same service, and IAM holds the resulting role name case-folded anyway
/// ([`name_key`]).
pub fn published_service_linked_role_name(service_principal: &str) -> Option<&'static str> {
    PUBLISHED_SERVICE_LINKED_ROLE_NAMES
        .iter()
        .find(|(principal, _)| principal.eq_ignore_ascii_case(service_principal))
        .map(|(_, role_name)| *role_name)
}

/// The service principals whose service-linked role AWS publishes a CUSTOM SUFFIX for.
///
/// "Some services do not support the CustomSuffix parameter. If you provide an optional
/// suffix and the operation fails, try the operation again without the suffix"
/// (`CreateServiceLinkedRole$CustomSuffix`): whether a suffix may be combined with the
/// service-provided prefix belongs to the SERVICE's registered role, not to the request, so
/// it is published per service exactly as the role's name is. A principal this list does not
/// name takes no suffix, and a create that supplies one for it is refused
/// ([`service_linked_role_accepts_custom_suffix`]) rather than filed under a name that
/// service will not recognise: the role's name is service-provided, and a suffix is part of it
/// only where that service publishes support for one.
///
/// Source: the "Using service-linked roles for <service>" page of each service's own user
/// guide, which says whether the role may carry a suffix. Amazon EC2 Auto Scaling's names the
/// role `AWSServiceRoleForAutoScaling` and documents a suffixed form beside it, created so an
/// account can hold more than one of them — "Service-linked roles for Amazon EC2 Auto
/// Scaling", which is why a caller creating that role through the IAM API may pass one.
///
/// Sorted by principal, which is also the lookup key.
pub const SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX: &[&str] = &["autoscaling.amazonaws.com"];

/// Whether the service-linked role AWS publishes for `service_principal` may carry a
/// `CustomSuffix` ([`SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX`]).
///
/// Matched without regard to ASCII case, for the same reason
/// [`published_service_linked_role_name`] is: a service principal is a DNS-style name, so a
/// differently-cased spelling addresses the same service.
#[must_use]
pub fn service_linked_role_accepts_custom_suffix(service_principal: &str) -> bool {
    SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX
        .iter()
        .any(|principal| principal.eq_ignore_ascii_case(service_principal))
}

/// How IAM refuses a `CreateServiceLinkedRole` that supplies a `CustomSuffix` for a service
/// whose role takes none.
///
/// Fixed text apart from the service principal, which is copied in exactly as the request
/// spelled it in `AWSServiceName`: that value is what says which service was asked for, and
/// the suffix itself is not named because no suffix at all would have been accepted.
#[must_use]
pub fn custom_suffix_not_allowed_message(service_principal: &str) -> String {
    format!("Custom suffix is not allowed for {service_principal}")
}

/// The catalog row whose PUBLISHED role name is `role_name` — its POSITION in
/// [`PUBLISHED_SERVICE_LINKED_ROLE_NAMES`], the service principal the role is linked
/// to, and the name AWS publishes for it — or `None` when no service publishes that
/// name.
///
/// The inverse of [`published_service_linked_role_name`], matched the same way IAM
/// resolves any entity name: "names are not distinguished by case"
/// (`CreateRole$RoleName`), so a request spelling the name in any case addresses the
/// same role, and the row carries the canonical spelling a read reports. The position
/// comes back with it because it is what identifies the row to
/// [`service_provisioned_role_id`].
pub fn published_service_linked_role(
    role_name: &str,
) -> Option<(usize, &'static str, &'static str)> {
    PUBLISHED_SERVICE_LINKED_ROLE_NAMES
        .iter()
        .enumerate()
        .find(|(_, (_, published))| published.eq_ignore_ascii_case(role_name))
        .map(|(row, (principal, published))| (row, *principal, *published))
}

#[cfg(test)]
mod remediation_tests {
    #[test]
    fn config_remediation_uses_its_own_role_and_published_policy() {
        let principal = "remediation.config.amazonaws.com";
        assert_eq!(
            super::published_service_linked_role_name(principal),
            Some("AWSServiceRoleForConfigRemediation")
        );
        let policy = crate::state::service_linked_role_policy(principal).unwrap();
        assert_eq!(policy.policy_name, "AWSConfigRemediationServiceRolePolicy");
        assert_eq!(policy.path, "/aws-service-role/");
    }
}
