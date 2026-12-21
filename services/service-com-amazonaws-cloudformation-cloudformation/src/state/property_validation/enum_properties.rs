// SPDX-License-Identifier: CC0-1.0

//! The set of values a resource type's REGISTRY SCHEMA states for a property, and the
//! sentence the schema validator reports a value outside it with.
//!
//! A resource type whose schema the registry holds is validated AGAINST that schema before
//! its handler is invoked, and a property the schema declares an `enum` for admits those
//! values and no other — so a declaration carrying one the schema does not state is one no
//! handler of the type could ever be given. The pre-deployment stage reports it, quoting the
//! rejected value and the values the property admits at that property's own path, and the
//! operation deploys nothing.
//!
//! That sentence is the SCHEMA VALIDATOR's ([`enum_failure_reason`]), which is what a client
//! reads for a type validated that way — not the `Property validation failure: […]` form
//! [`super::failure_reason`] words for a property whose admitted set this emulator knows from
//! the type's published property reference alone. That is why this is a module of its own
//! rather than another column on [`super::CONSTRAINED_PROPERTIES`]: the two catalogues answer
//! the same QUESTION from different sources — a type's registry schema here, its published
//! property reference there — and a source decides both the set and the sentence a value
//! outside it is refused with, which is the same split the sibling questions of that stage
//! are already in ([`super::declared_properties`], [`super::patterned_properties`]).
//!
//! Where the schema states the `enum` on a member NESTED inside a structured property, that
//! member is what is judged: a schema's `enum` belongs to the property it is declared on
//! wherever that property sits in the declaration, so the stage steps down to it through the
//! members above it and reports the refusal at that member's own place — which is why a row
//! names the CHAIN of members from the resource's property document down to the judged value
//! ([`EnumProperty::property`]) rather than one property name.
//!
//! A step of that chain the declaration states a LIST at is taken over EVERY ELEMENT of it,
//! because what the schema states the `enum` on is the items of the list — whether the list is
//! the judged property itself (a list of values) or a list of structures the judged member sits
//! inside, at any depth. So every value the chain names is held to the set, the first one
//! outside it is what the stage reports, and the path it reports names THAT value: the JSON
//! pointer of the member chain with the zero-based INDEX of each element the chain stepped
//! through, which is the one walk of this stage that answers where a nested judged value sits
//! ([`super::judged_at`]).
//!
//! The catalogue is the same kind as the rest of that stage's: one row per (resource type,
//! property) whose schema-stated value set this emulator knows, so a property no row covers
//! is left to the service that owns the resource rather than guessed at — and a value that is
//! not text (an expression this service left unevaluated, a structure the author wrote where
//! the schema states a string) is admitted here, because it is no value of the set either way.

use super::{member_path, PropertyFailure, StoredResource};

/// One property whose admitted values its type's registry schema states as an `enum`.
#[derive(Debug, Clone, Copy)]
pub struct EnumProperty {
    /// The resource type the property belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the
    /// property the schema states the `enum` on, each spelled as a template spells it: one
    /// name for a property of the resource itself, and the members stepped through for one
    /// nested inside a structured property. A step that passes THROUGH a list is taken over
    /// every element of it, so one row judges every value of its kind the declaration states,
    /// each at its own pointer.
    pub property: &'static [&'static str],
    /// The values the schema states, in the order it declares them — which is also the order
    /// a refusal lists them in, since what the author has to act on is the set as the schema
    /// publishes it.
    pub values: &'static [&'static str],
}

/// The `enum` the registry schema of `AWS::S3::Bucket` states for the Transfer Acceleration
/// state its `AccelerateConfiguration` names, in the order that schema states them.
///
/// These are the two states a bucket can be put in — "Enabled – Enables accelerated data
/// transfers to the bucket. Suspended – Disables accelerated data transfers to the bucket"
/// (`PutBucketAccelerateConfiguration`'s own documentation), which is Amazon S3's own
/// `BucketAccelerateStatus` (`smithy_query(query="shape", shape="BucketAccelerateStatus")` of
/// the `s3` model). The order below is the order a refusal lists the set back in.
pub const S3_BUCKET_ACCELERATION_STATUS_VALUES: &[&str] = &["Enabled", "Suspended"];

/// The `enum` the registry schema of `AWS::LakeFormation::PrincipalPermissions` states for
/// the items of its two permission lists, in the order that schema states them.
///
/// These are the values of Lake Formation's own `Permission`
/// (`smithy_query(query="shape", shape="Permission")` of the `lakeformation` model: "Lake
/// Formation defines privileges to grant and revoke access to metadata in the Data Catalog
/// and data organized in underlying data storage"), in that enum's declaration order, AS THE
/// TYPE'S SCHEMA CARRIES THEM. The model has since added three more —
/// `CREATE_LF_TAG_EXPRESSION`, `CREATE_CATALOG` and `SUPER_USER` — which this type's schema
/// does not state, so a declaration naming one of those is refused by the schema exactly as
/// any other value outside it is, and the set a refusal lists back is this one. What a
/// client may grant through Lake Formation's own `GrantPermissions` is the API's whole enum;
/// what a TEMPLATE of this type may declare is what its schema states.
pub const LAKEFORMATION_PERMISSIONS_VALUES: &[&str] = &[
    "ALL",
    "SELECT",
    "ALTER",
    "DROP",
    "DELETE",
    "INSERT",
    "DESCRIBE",
    "CREATE_DATABASE",
    "CREATE_TABLE",
    "DATA_LOCATION_ACCESS",
    "CREATE_LF_TAG",
    "ASSOCIATE",
    "GRANT_WITH_LF_TAG_EXPRESSION",
];

/// The `enum` the registry schema of `AWS::DirectConnect::ResiliencyGroup` states for the
/// resiliency model the group is created to meet.
///
/// These are the values of AWS Direct Connect's own `ResiliencyModel`
/// (`smithy_query(query="shape", shape="ResiliencyModel")` of the
/// `com-amazonaws-directconnect-overtureservice` model), in that enum's declaration order,
/// which is also what `CreateResiliencyGroup$intendedResiliencyModel` documents: "The valid
/// values are maximum-resiliency, high-resiliency, and basic-resiliency." The order is the
/// one a refusal lists them back in, since what the author has to act on is the set as the
/// schema publishes it.
pub const RESILIENCY_MODEL_VALUES: &[&str] = &[
    "maximum-resiliency",
    "high-resiliency",
    "basic-resiliency",
];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for the mode the
/// domain's members authenticate with, in the order that schema states them.
///
/// These are the values of SageMaker's own `AuthMode` (`smithy_query(query="shape",
/// shape="AuthMode")` of the `sagemaker` model), the enum `CreateDomain$AuthMode` targets:
/// "The mode of authentication that members use to access the domain" is either IAM Identity
/// Center or IAM itself. The order is the one a refusal lists them back in, since what the
/// author has to act on is the set as the schema publishes it.
pub const SAGEMAKER_AUTH_MODE_VALUES: &[&str] = &["SSO", "IAM"];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for the way the domain's
/// apps reach the network, in the order that schema states them.
///
/// These are the values of SageMaker's own `AppNetworkAccessType`
/// (`smithy_query(query="shape", shape="AppNetworkAccessType")` of the `sagemaker` model), the
/// enum `CreateDomain$AppNetworkAccessType` targets: a domain's apps either reach the internet
/// directly or are confined to the VPC the domain communicates through. The order is the one a
/// refusal lists them back in, since what the author has to act on is the set as the schema
/// publishes it.
pub const SAGEMAKER_APP_NETWORK_ACCESS_TYPE_VALUES: &[&str] = &["PublicInternetOnly", "VpcOnly"];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for WHO manages the
/// security groups of the domain's apps, in the order that schema states them.
///
/// These are the values of SageMaker's own `AppSecurityGroupManagement`
/// (`smithy_query(query="shape", shape="AppSecurityGroupManagement")` of the same model), the
/// enum `CreateDomain$AppSecurityGroupManagement` targets: the service manages them, or the
/// customer does.
pub const SAGEMAKER_APP_SECURITY_GROUP_MANAGEMENT_VALUES: &[&str] = &["Service", "Customer"];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for whether a home file
/// system is created for the domain, in the order that schema states them.
///
/// These are the values of SageMaker's own `HomeEfsFileSystemCreation`
/// (`smithy_query(query="shape", shape="HomeEfsFileSystemCreation")` of the same model:
/// "Indicates whether a home EFS file system is created for the domain"), the enum
/// `CreateDomain$HomeEfsFileSystemCreation` targets.
pub const SAGEMAKER_HOME_EFS_FILE_SYSTEM_CREATION_VALUES: &[&str] = &["Enabled", "Disabled"];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for whether the domain
/// propagates its custom tags, in the order that schema states them.
///
/// These are the values of SageMaker's own `TagPropagation` (`smithy_query(query="shape",
/// shape="TagPropagation")` of the same model), the enum `CreateDomain$TagPropagation` targets.
pub const SAGEMAKER_TAG_PROPAGATION_VALUES: &[&str] = &["ENABLED", "DISABLED"];

/// The `enum` the registry schema of `AWS::SageMaker::ModelCard` states for the status a model
/// card is in, in the order that schema states them.
///
/// These are the values of SageMaker's own `ModelCardStatus` (`smithy_query(query="shape",
/// shape="ModelCardStatus")` of the same model), the enum `CreateModelCard$ModelCardStatus`
/// targets: a card is a draft, is pending review, is approved, or is archived. The order is the
/// one a refusal lists them back in, since what the author has to act on is the set as the schema
/// publishes it.
pub const SAGEMAKER_MODEL_CARD_STATUS_VALUES: &[&str] =
    &["Draft", "PendingReview", "Approved", "Archived"];

/// The `enum` the registry schema of `AWS::SageMaker::Domain` states for the member of its
/// `DomainSettings` that attaches a user profile name to the execution role, in the order that
/// schema states them.
///
/// These are the values of SageMaker's own `ExecutionRoleIdentityConfig`
/// (`smithy_query(query="shape", shape="ExecutionRoleIdentityConfig")` of the same model), the
/// enum `DomainSettings$ExecutionRoleIdentityConfig` targets — the member sitting one level down
/// inside that structured property.
pub const SAGEMAKER_EXECUTION_ROLE_IDENTITY_CONFIG_VALUES: &[&str] =
    &["USER_PROFILE_NAME", "DISABLED"];

/// The `enum` the registry schema of `AWS::HealthLake::FHIRDatastore` states for the FHIR
/// release version the data store hosts.
///
/// These are the values of AWS HealthLake's own `FHIRVersion`
/// (`smithy_query(query="shape", shape="FHIRVersion")` of the
/// `com-amazonaws-healthlake-healthlake` model: "The FHIR version supported by the data
/// store"), in that enum's declaration order, which is also what
/// `CreateFHIRDatastore$DatastoreTypeVersion` documents: "Current support is for version
/// R4." The order is the one a refusal lists them back in.
pub const FHIR_VERSION_VALUES: &[&str] = &["R4"];

/// The `enum` the registry schema of `AWS::HealthLake::DataTransformationProfile` states for
/// the source data format the profile converts from.
///
/// These are the values of that service's own `SourceFormat` (`smithy_query(query="shape",
/// shape="SourceFormat")` of the same model), in that enum's declaration order, which
/// `CreateDataTransformationProfile$SourceFormat` documents as "Consolidated Clinical
/// Document Architecture (C-CDA) or Comma-separated values (CSV)".
pub const SOURCE_FORMAT_VALUES: &[&str] = &["CCDA", "CSV"];

/// The `enum` the registry schema of `AWS::Bedrock::Blueprint` states for the KIND of content a
/// blueprint extracts from, in the order that schema states them — which is the order a refusal
/// lists the set back in.
///
/// These are the values of Amazon Bedrock Data Automation's own `Type` (`smithy_query(
/// query="shape", shape="Type", model_path="services/\
/// service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/\
/// smithy-model/\
/// com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice.json")`), the enum
/// `CreateBlueprint$type` targets and the one member of a blueprint that decides which modality
/// its schema is read against, in that enum's declaration order.
pub const BEDROCK_BLUEPRINT_TYPE_VALUES: &[&str] = &["DOCUMENT", "IMAGE", "AUDIO", "VIDEO"];

/// The `enum` the registry schemas of `AWS::Bedrock::Blueprint` and
/// `AWS::Bedrock::DataAutomationProject` state for the STAGE the resource is created in, in the
/// order those schemas state them.
///
/// These are the values of that service's own `BlueprintStage` ("Stage of the Blueprint") and
/// `DataAutomationProjectStage` ("Stage of the Project"), which `CreateBlueprint$blueprintStage`
/// and `CreateDataAutomationProject$projectStage` target: a resource is drafted in the
/// development stage and promoted to the live one, and both enums declare exactly the pair
/// below, in this order.
pub const BEDROCK_DATA_AUTOMATION_STAGE_VALUES: &[&str] = &["DEVELOPMENT", "LIVE"];

/// The `enum` the registry schema of `AWS::Bedrock::DataAutomationProject` states for the KIND
/// of inference a project is invoked for, in the order that schema states them.
///
/// These are the values of that service's own `DataAutomationProjectType` ("Type of the
/// DataAutomationProject"), the enum `CreateDataAutomationProject$projectType` targets, whose
/// declaration order is the one below — the asynchronous kind being the member that enum
/// defaults to.
pub const BEDROCK_DATA_AUTOMATION_PROJECT_TYPE_VALUES: &[&str] = &["ASYNC", "SYNC"];

/// The `enum` the registry schema of `AWS::Bedrock::Flow` states for the KIND of each node of
/// a flow's definition, in the order that schema states them.
///
/// These are the values of Amazon Bedrock Agent's own `FlowNodeType`
/// (`smithy_query(query="shape", shape="FlowNodeType")` of the
/// `com-amazonaws-bedrockagent-amazonbedrockagentbuildtimelambda` model), the enum
/// `FlowNodeType` targets: "the type of node. This value must match the name of the key that
/// you provide in the configuration". The TYPE'S SCHEMA states them in the order below, which
/// is the order a refusal lists the set back in; it differs from the order that model declares
/// them in by one neighbouring pair (`Agent` before `Storage`), the schema being what a
/// template is held to.
pub const BEDROCK_FLOW_NODE_TYPE_VALUES: &[&str] = &[
    "Input",
    "Output",
    "KnowledgeBase",
    "Condition",
    "Lex",
    "Prompt",
    "LambdaFunction",
    "Agent",
    "Storage",
    "Retrieval",
    "Iterator",
    "Collector",
    "InlineCode",
    "Loop",
    "LoopInput",
    "LoopController",
];

/// The `enum` the registry schema of `AWS::MediaLive::CloudWatchAlarmTemplate` states for the
/// comparison the generated alarm makes, in the order that schema states them — which is also the
/// order a refusal lists the set back in.
///
/// These are the values of AWS Elemental MediaLive's own
/// `CloudWatchAlarmTemplateComparisonOperator` (`smithy_query(query="shape",
/// shape="CloudWatchAlarmTemplateComparisonOperator")` of the
/// `com-amazonaws-medialive-medialive` model: "The comparison operator used to compare the
/// specified statistic and the threshold"), in that enum's declaration order.
pub const MEDIALIVE_ALARM_COMPARISON_OPERATOR_VALUES: &[&str] = &[
    "GreaterThanOrEqualToThreshold",
    "GreaterThanThreshold",
    "LessThanThreshold",
    "LessThanOrEqualToThreshold",
];

/// The `enum` that schema states for the statistic the alarm compares: MediaLive's own
/// `CloudWatchAlarmTemplateStatistic` ("The statistic to apply to the alarm's metric data"), in
/// that enum's declaration order.
pub const MEDIALIVE_ALARM_STATISTIC_VALUES: &[&str] =
    &["SampleCount", "Average", "Sum", "Minimum", "Maximum"];

/// The `enum` that schema states for the kind of resource the alarms are generated for:
/// MediaLive's own `CloudWatchAlarmTemplateTargetResourceType` ("The resource type this template
/// should dynamically generate cloudwatch metric alarms for"), in that enum's declaration order.
pub const MEDIALIVE_ALARM_TARGET_RESOURCE_TYPE_VALUES: &[&str] = &[
    "CLOUDFRONT_DISTRIBUTION",
    "MEDIALIVE_MULTIPLEX",
    "MEDIALIVE_CHANNEL",
    "MEDIALIVE_INPUT_DEVICE",
    "MEDIAPACKAGE_CHANNEL",
    "MEDIAPACKAGE_ORIGIN_ENDPOINT",
    "MEDIACONNECT_FLOW",
    "S3_BUCKET",
    "MEDIATAILOR_PLAYBACK_CONFIGURATION",
    "ELEMENTAL_INFERENCE_FEED",
];

/// The `enum` that schema states for how the alarm treats missing data points: MediaLive's own
/// `CloudWatchAlarmTemplateTreatMissingData` ("Specifies how missing data points are treated when
/// evaluating the alarm's condition"), in that enum's declaration order.
pub const MEDIALIVE_ALARM_TREAT_MISSING_DATA_VALUES: &[&str] =
    &["notBreaching", "breaching", "ignore", "missing"];

/// The `enum` the registry schema of `AWS::MediaLive::EventBridgeRuleTemplate` states for the
/// kind of event the rule matches: MediaLive's own `EventBridgeRuleTemplateEventType` ("The type
/// of event to match with the rule"), in that enum's declaration order.
pub const MEDIALIVE_RULE_TEMPLATE_EVENT_TYPE_VALUES: &[&str] = &[
    "MEDIALIVE_MULTIPLEX_ALERT",
    "MEDIALIVE_MULTIPLEX_STATE_CHANGE",
    "MEDIALIVE_CHANNEL_ALERT",
    "MEDIALIVE_CHANNEL_INPUT_CHANGE",
    "MEDIALIVE_CHANNEL_STATE_CHANGE",
    "MEDIAPACKAGE_INPUT_NOTIFICATION",
    "MEDIAPACKAGE_KEY_PROVIDER_NOTIFICATION",
    "MEDIAPACKAGE_HARVEST_JOB_NOTIFICATION",
    "SIGNAL_MAP_ACTIVE_ALARM",
    "MEDIACONNECT_ALERT",
    "MEDIACONNECT_SOURCE_HEALTH",
    "MEDIACONNECT_OUTPUT_HEALTH",
    "MEDIACONNECT_FLOW_STATUS_CHANGE",
];

/// The two `enum`s the registry schema of `AWS::MediaLive::SdiSource` states: MediaLive's own
/// `SdiSourceMode` ("the mode for handling the quad-link signal") and `SdiSourceType` (a
/// single-link or one part of a quad-link source), each in that enum's declaration order.
pub const MEDIALIVE_SDI_SOURCE_MODE_VALUES: &[&str] = &["QUADRANT", "INTERLEAVE"];
/// See [`MEDIALIVE_SDI_SOURCE_MODE_VALUES`].
pub const MEDIALIVE_SDI_SOURCE_TYPE_VALUES: &[&str] = &["SINGLE", "QUAD"];

/// The `enum` the registry schema of `AWS::MediaLive::Cluster` states for the kind of cluster:
/// MediaLive's own `ClusterType`, whose one value is the on-premises estate MediaLive Anywhere
/// runs channels on.
pub const MEDIALIVE_CLUSTER_TYPE_VALUES: &[&str] = &["ON_PREMISES"];

/// The properties this stage knows a schema-stated value set of.
///
/// Source for each row: the `enum` the resource type's REGISTRY SCHEMA states for the
/// property. That is the set the schema validation holds a declaration to — a value outside
/// it never reaches the owning service at all — and it is not always the whole of the enum
/// that service's own API publishes today ([`LAKEFORMATION_PERMISSIONS_VALUES`] says where
/// the two differ for the rows below).
///
/// The first row is the Transfer Acceleration state an `AWS::S3::Bucket`'s
/// `AccelerateConfiguration` names ([`S3_BUCKET_ACCELERATION_STATUS_VALUES`]), a member nested
/// one level down in that structured property. The next two rows are the permission lists an
/// `AWS::LakeFormation::PrincipalPermissions` grants with: `Permissions`, "the permissions
/// granted … on the resource", and `PermissionsWithGrantOption`, "indicates a list of the
/// granted permissions that the principal may pass to other users" — each a `PermissionList`
/// of Lake Formation's own `Permission` enum
/// ([`LAKEFORMATION_PERMISSIONS_VALUES`]). The third is the `IntendedResiliencyModel` an
/// `AWS::DirectConnect::ResiliencyGroup` is created to meet ([`RESILIENCY_MODEL_VALUES`]).
/// The fourth is the `MergeType` of an `AWS::AppSync::SourceApiAssociation`'s merge
/// configuration ([`APPSYNC_MERGE_TYPE_VALUES`]), a member nested one level down in that
/// property's structure. The fifth is the `AuthMode` an `AWS::SageMaker::Domain`'s members
/// authenticate with ([`SAGEMAKER_AUTH_MODE_VALUES`]), beside the rest of that type's own
/// schema-stated sets: how its apps reach the network
/// ([`SAGEMAKER_APP_NETWORK_ACCESS_TYPE_VALUES`]), who manages their security groups, whether a
/// home file system is created for it and whether its custom tags propagate, and — one level
/// down inside its `DomainSettings` — whether a user profile name is attached to the execution
/// role. The next two are the AWS HealthLake
/// pair: the `DatastoreTypeVersion` of a FHIR data store ([`FHIR_VERSION_VALUES`]) and the
/// `SourceFormat` of a data transformation profile ([`SOURCE_FORMAT_VALUES`]). The last two are
/// the Amazon API Gateway pair: the `KeyType` of an association
/// ([`APIGATEWAY_USAGE_PLAN_KEY_TYPE_VALUES`]) and the `Period` of a usage plan's quota
/// ([`APIGATEWAY_QUOTA_PERIOD_VALUES`]), the second of them a member nested one level down in
/// that structured property. The next is the `Type` of each NODE of an `AWS::Bedrock::Flow`'s
/// definition ([`BEDROCK_FLOW_NODE_TYPE_VALUES`]), a member nested inside the elements of a
/// list inside that structured property. The next is the `DatasetType` of an
/// `AWS::Personalize::Dataset` ([`PERSONALIZE_DATASET_TYPE_VALUES`]), a property of the
/// resource itself. The last five are the AWS Elemental MediaPackage v2 group: a channel's
/// `InputType` and `OutputLockingMode`, and an origin endpoint's `ContainerType`,
/// `UriSeparator` and `StreamNameOutputMode` ([`MEDIAPACKAGEV2_INPUT_TYPE_VALUES`] and the
/// sets beside it). The last two are an `AWS::Kinesis::Stream`'s `RecordDistributionStrategy`,
/// a property of the resource itself, and the `StreamMode` of its `StreamModeDetails`, a member
/// nested inside that structured property.
/// nested inside that structured property. The last two are the ARC Zonal Shift pair: the
/// `Status` of an `AWS::ARCZonalShift::AutoshiftObserverNotificationStatus`, whose schema
/// states the OPTED-IN value alone ([`ARC_OBSERVER_NOTIFICATION_STATUS_VALUES`]), and the
/// `ZonalAutoshiftStatus` of an `AWS::ARCZonalShift::ZonalAutoshiftConfiguration`, whose
/// schema states both ([`ARC_ZONAL_AUTOSHIFT_STATUS_VALUES`]) — each a property of the
/// resource itself. The last four are the Amazon Bedrock Data Automation group, each a property
/// of the resource itself: the `Type` of an `AWS::Bedrock::Blueprint`
/// ([`BEDROCK_BLUEPRINT_TYPE_VALUES`]), that blueprint's `BlueprintStage` and the
/// `ProjectStage` of an `AWS::Bedrock::DataAutomationProject`
/// ([`BEDROCK_DATA_AUTOMATION_STAGE_VALUES`], the one set both schemas state), and that
/// project's `ProjectType` ([`BEDROCK_DATA_AUTOMATION_PROJECT_TYPE_VALUES`]). The next two are
/// the Amazon Inspector pair, each a property of the resource itself: the `FilterAction` an
/// `AWS::InspectorV2::Filter` applies to the findings it matches
/// ([`INSPECTORV2_FILTER_ACTION_VALUES`]) and the `Level` an
/// `AWS::InspectorV2::CodeSecurityScanConfiguration` applies at
/// ([`INSPECTORV2_CONFIGURATION_LEVEL_VALUES`]). The last rows are
/// the `AWS::DynamoDB::Table` group ([`DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES`] and the sets
/// beside it): the type of each attribute the table defines and the role of each key schema
/// element — the table's own and each secondary index's, every one of them nested inside a list
/// — what each index projects, what the table's stream captures, the encryption type its
/// specification asks for, the precision its Kinesis destination stamps records with, the format
/// and the compression an import reads its source in, and which keys its Contributor Insights
/// reports on. The last rows are the AWS Elemental MediaLive group, each a property of the
/// resource itself: an alarm template's `ComparisonOperator`, `Statistic`, `TargetResourceType`
/// and `TreatMissingData` ([`MEDIALIVE_ALARM_COMPARISON_OPERATOR_VALUES`] and the sets beside
/// it), a rule template's `EventType`, an SDI source's `Mode` and `Type`, and a cluster's
/// `ClusterType`. The last row is the KIND OF SOURCE an
/// `AWS::Redshift::EventSubscription` publishes events for
/// ([`REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES`]), a property of the resource itself.
pub const ENUM_PROPERTIES: &[EnumProperty] = &[
    // The Transfer Acceleration state an `AWS::S3::Bucket` is put in, which its schema states
    // as an `enum` on the one member its `AccelerateConfiguration` publishes
    // ([`S3_BUCKET_ACCELERATION_STATUS_VALUES`]): the member sits one level down, inside that
    // structure, and a value outside the set names a state no handler of the type could be
    // given — so the schema validation refuses the operation before any bucket is created.
    EnumProperty {
        resource_type: crate::state::template::S3_BUCKET,
        property: &[
            crate::state::provisioner::ACCELERATE_CONFIGURATION,
            super::nested_declared_members::ACCELERATION_STATUS,
        ],
        values: S3_BUCKET_ACCELERATION_STATUS_VALUES,
    },
    EnumProperty {
        resource_type:
            crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PRINCIPAL_PERMISSIONS,
        property: &["Permissions"],
        values: LAKEFORMATION_PERMISSIONS_VALUES,
    },
    EnumProperty {
        resource_type:
            crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PRINCIPAL_PERMISSIONS,
        property: &["PermissionsWithGrantOption"],
        values: LAKEFORMATION_PERMISSIONS_VALUES,
    },
    // The resiliency model an `AWS::DirectConnect::ResiliencyGroup` is created to meet: a
    // value outside that enum is one no handler of the type could be given, so the schema
    // validation refuses it — and the RESOURCE fails on it rather than the template.
    EnumProperty {
        resource_type: crate::state::template::DIRECT_CONNECT_RESILIENCY_GROUP,
        property: &["IntendedResiliencyModel"],
        values: RESILIENCY_MODEL_VALUES,
    },
    // `AWS::AppSync::SourceApiAssociation`'s merge configuration carries which merging option
    // the link is made under, and the schema states that member's `enum`: the value set is
    // AppSync's own `MergeType` ([`APPSYNC_MERGE_TYPE_VALUES`]), and the member sits one level
    // down, inside the `SourceApiAssociationConfig` structure.
    EnumProperty {
        resource_type: crate::state::template::APPSYNC_SOURCE_API_ASSOCIATION,
        property: &["SourceApiAssociationConfig", "MergeType"],
        values: APPSYNC_MERGE_TYPE_VALUES,
    },
    // The mode an `AWS::SageMaker::Domain`'s members authenticate with: a value outside that
    // enum is one no handler of the type could be given, so the schema validation refuses it
    // before the domain is created anywhere — which is what rolls the stack back rather than
    // leaving a domain the owning service would have refused.
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["AuthMode"],
        values: SAGEMAKER_AUTH_MODE_VALUES,
    },
    // ...and every other member of that type's property document whose value set its schema
    // states as an `enum`, each held to that set the same way: the mode its apps reach the
    // network in, who manages their security groups, whether a home file system is created for
    // the domain and whether its custom tags propagate — and, one level down inside the
    // `DomainSettings` structure, whether a user profile name is attached to the execution role.
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["AppNetworkAccessType"],
        values: SAGEMAKER_APP_NETWORK_ACCESS_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["AppSecurityGroupManagement"],
        values: SAGEMAKER_APP_SECURITY_GROUP_MANAGEMENT_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["HomeEfsFileSystemCreation"],
        values: SAGEMAKER_HOME_EFS_FILE_SYSTEM_CREATION_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["TagPropagation"],
        values: SAGEMAKER_TAG_PROPAGATION_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN,
        property: &["DomainSettings", "ExecutionRoleIdentityConfig"],
        values: SAGEMAKER_EXECUTION_ROLE_IDENTITY_CONFIG_VALUES,
    },
    // The status an `AWS::SageMaker::ModelCard` is created in, which that type's schema states as
    // an `enum` too: a value outside it is one no handler of the type could be given, so the
    // schema validation refuses it before the card is created anywhere — which is what fails the
    // RESOURCE and rolls the stack back rather than leaving a card the owning service would have
    // refused.
    EnumProperty {
        resource_type: crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_CARD,
        property: &["ModelCardStatus"],
        values: SAGEMAKER_MODEL_CARD_STATUS_VALUES,
    },
    // The FHIR release version an `AWS::HealthLake::FHIRDatastore` hosts, and the source data
    // format an `AWS::HealthLake::DataTransformationProfile` converts from: each is a value
    // no handler of its type could be given outside the set its schema states, so the schema
    // validation refuses it — and the RESOURCE fails on it rather than the template.
    EnumProperty {
        resource_type: crate::state::template::HEALTHLAKE_FHIR_DATASTORE,
        property: &["DatastoreTypeVersion"],
        values: FHIR_VERSION_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::HEALTHLAKE_DATA_TRANSFORMATION_PROFILE,
        property: &["SourceFormat"],
        values: SOURCE_FORMAT_VALUES,
    },
    // The kind of key an `AWS::ApiGateway::UsagePlanKey` puts in the plan, and the time period
    // an `AWS::ApiGateway::UsagePlan`'s quota applies over: each is a value no handler of its
    // type could be given outside the set its schema states, so the schema validation refuses
    // it before anything is asked of API Gateway — which is what rolls the stack back rather
    // than leaving an association or a plan that service would have refused.
    EnumProperty {
        resource_type: crate::state::template::APIGATEWAY_USAGE_PLAN_KEY,
        property: &["KeyType"],
        values: APIGATEWAY_USAGE_PLAN_KEY_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::APIGATEWAY_USAGE_PLAN,
        property: &["Quota", "Period"],
        values: APIGATEWAY_QUOTA_PERIOD_VALUES,
    },
    // The KIND of each node of an `AWS::Bedrock::Flow`'s definition: the schema states that
    // `enum` on the `Type` of a node, and the nodes are a LIST inside the `Definition`
    // structure — so the chain steps through that list and every node declared is held to the
    // set, at its own element. A value outside it is one no handler of the type could be given,
    // so the schema validation refuses it before anything is asked of Amazon Bedrock Agent.
    EnumProperty {
        resource_type: crate::state::template::BEDROCK_FLOW,
        property: &["Definition", "Nodes", "Type"],
        values: BEDROCK_FLOW_NODE_TYPE_VALUES,
    },
    // The KIND of data an `AWS::Personalize::Dataset` holds: a value outside the set its schema
    // states is one no handler of the type could be given, so the schema validation refuses it
    // before anything is asked of Amazon Personalize — which is what fails the RESOURCE and
    // rolls the stack back rather than leaving a dataset that service would have refused.
    EnumProperty {
        resource_type: crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET,
        property: &["DatasetType"],
        values: PERSONALIZE_DATASET_TYPE_VALUES,
    },
    // The AWS Elemental MediaPackage v2 pair of types that publish an `enum` property of their
    // own: a CHANNEL's `InputType` — "it defines whether the channel allows CMAF ingest, HLS
    // ingest, or server-side multiview output" — and its `OutputLockingMode`, and an ORIGIN
    // ENDPOINT's `ContainerType` — "the type of container to attach to this origin endpoint" —
    // with the two settings that shape the URIs it publishes. Each is a value no handler of its
    // type could be given outside the set its schema states, so the schema validation refuses
    // it before anything is asked of MediaPackage v2 — which is what fails the RESOURCE and
    // rolls the stack back rather than leaving a channel or an endpoint that service would have
    // refused.
    EnumProperty {
        resource_type: crate::state::template::MEDIAPACKAGEV2_CHANNEL,
        property: &["InputType"],
        values: MEDIAPACKAGEV2_INPUT_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::MEDIAPACKAGEV2_CHANNEL,
        property: &["OutputLockingMode"],
        values: MEDIAPACKAGEV2_OUTPUT_LOCKING_MODE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::MEDIAPACKAGEV2_ORIGIN_ENDPOINT,
        property: &["ContainerType"],
        values: MEDIAPACKAGEV2_CONTAINER_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::MEDIAPACKAGEV2_ORIGIN_ENDPOINT,
        property: &["UriSeparator"],
        values: MEDIAPACKAGEV2_URI_SEPARATOR_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::MEDIAPACKAGEV2_ORIGIN_ENDPOINT,
        property: &["StreamNameOutputMode"],
        values: MEDIAPACKAGEV2_STREAM_NAME_OUTPUT_MODE_VALUES,
    },
    // The AWS Elemental MediaLive group: the four `enum` properties an
    // `AWS::MediaLive::CloudWatchAlarmTemplate` publishes — the comparison the alarm makes, the
    // statistic it compares, the kind of resource it is generated for and how it treats missing
    // data — the kind of event an `AWS::MediaLive::EventBridgeRuleTemplate` matches, the two an
    // `AWS::MediaLive::SdiSource` is created as, and the kind of cluster an
    // `AWS::MediaLive::Cluster` is. Each is a value no handler of its type could be given outside
    // the set its schema states, so the schema validation refuses it before anything is asked of
    // MediaLive — which is what fails the RESOURCE and rolls the stack back rather than refusing
    // the whole template or leaving a template that service would have refused.
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
        property: &["ComparisonOperator"],
        values: MEDIALIVE_ALARM_COMPARISON_OPERATOR_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
        property: &["Statistic"],
        values: MEDIALIVE_ALARM_STATISTIC_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
        property: &["TargetResourceType"],
        values: MEDIALIVE_ALARM_TARGET_RESOURCE_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
        property: &["TreatMissingData"],
        values: MEDIALIVE_ALARM_TREAT_MISSING_DATA_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE,
        property: &["EventType"],
        values: MEDIALIVE_RULE_TEMPLATE_EVENT_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_SDI_SOURCE,
        property: &["Mode"],
        values: MEDIALIVE_SDI_SOURCE_MODE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_SDI_SOURCE,
        property: &["Type"],
        values: MEDIALIVE_SDI_SOURCE_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::medialive_resources::MEDIALIVE_CLUSTER,
        property: &["ClusterType"],
        values: MEDIALIVE_CLUSTER_TYPE_VALUES,
    },
    // The two `enum` properties of an `AWS::Kinesis::Stream`: how the stream spreads a record
    // over its shards, and the capacity mode the stream is opened in — the latter nested one
    // level down inside the `StreamModeDetails` structure. A value outside either set is one no
    // handler of the type could be given, so the schema validation refuses it before anything is
    // asked of Amazon Kinesis Data Streams.
    EnumProperty {
        resource_type: crate::state::template::KINESIS_STREAM,
        property: &["RecordDistributionStrategy"],
        values: KINESIS_RECORD_DISTRIBUTION_STRATEGY_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::KINESIS_STREAM,
        property: &["StreamModeDetails", "StreamMode"],
        values: KINESIS_STREAM_MODE_VALUES,
    },
    // The two ARC Zonal Shift status properties: the setting an
    // `AWS::ARCZonalShift::AutoshiftObserverNotificationStatus` puts in force for the account,
    // and the status an `AWS::ARCZonalShift::ZonalAutoshiftConfiguration` authorises ARC to
    // shift traffic away for the resource with. A value outside either set is one no handler of
    // its type could be given, so the schema validation refuses it before anything is asked of
    // Amazon Application Recovery Controller — which is what rolls the stack back rather than
    // leaving a setting or a configuration that service would have refused.
    EnumProperty {
        resource_type:
            crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS,
        property: &["Status"],
        values: ARC_OBSERVER_NOTIFICATION_STATUS_VALUES,
    },
    EnumProperty {
        resource_type:
            crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_ZONAL_AUTOSHIFT_CONFIGURATION,
        property: &["ZonalAutoshiftStatus"],
        values: ARC_ZONAL_AUTOSHIFT_STATUS_VALUES,
    },
    // The Amazon Bedrock Data Automation group: the KIND of content an `AWS::Bedrock::Blueprint`
    // extracts from, the stage that blueprint and an `AWS::Bedrock::DataAutomationProject` are
    // each created in, and the kind of inference that project is invoked for. A value outside
    // any of those sets is one no handler of its type could be given, so the schema validation
    // refuses it before anything is asked of Amazon Bedrock Data Automation — which is what
    // rolls the stack back rather than leaving a blueprint or a project that service would have
    // refused.
    EnumProperty {
        resource_type: crate::state::template::BEDROCK_BLUEPRINT,
        property: &["Type"],
        values: BEDROCK_BLUEPRINT_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::BEDROCK_BLUEPRINT,
        property: &["BlueprintStage"],
        values: BEDROCK_DATA_AUTOMATION_STAGE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::BEDROCK_DATA_AUTOMATION_PROJECT,
        property: &["ProjectStage"],
        values: BEDROCK_DATA_AUTOMATION_STAGE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::template::BEDROCK_DATA_AUTOMATION_PROJECT,
        property: &["ProjectType"],
        values: BEDROCK_DATA_AUTOMATION_PROJECT_TYPE_VALUES,
    },
    // The ACTION an `AWS::InspectorV2::Filter` applies to the findings it matches: a value
    // outside that enum is one no handler of the type could be given, so the schema validation
    // refuses it before anything is asked of Amazon Inspector — which is what rolls the stack
    // back rather than leaving a filter that service would have refused.
    EnumProperty {
        resource_type: crate::state::provisioner::inspectorv2_resources::INSPECTORV2_FILTER,
        property: &["FilterAction"],
        values: INSPECTORV2_FILTER_ACTION_VALUES,
    },
    // The LEVEL an `AWS::InspectorV2::CodeSecurityScanConfiguration` applies at, the same
    // question asked of the other type of that service.
    EnumProperty {
        resource_type:
            crate::state::provisioner::inspectorv2_resources::INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION,
        property: &["Level"],
        values: INSPECTORV2_CONFIGURATION_LEVEL_VALUES,
    },
    // The `AWS::DynamoDB::Table` group: every member of that type's property document whose
    // value set Amazon DynamoDB states as an `enum` of its own, each held to that set wherever
    // the declaration states it — the TYPE of each attribute the table defines and the ROLE of
    // each key schema element (the table's own and each secondary index's), both nested inside
    // lists; what each index PROJECTS; what the table's stream captures; and the encryption type
    // its `SSESpecification` asks for. A value outside one of those sets is one no handler of
    // the type could be given, so the schema validation refuses it before anything is asked of
    // DynamoDB — which is what fails the RESOURCE and rolls the stack back rather than leaving
    // a table that service would have refused.
    //
    // The type's `BillingMode` and `TableClass` are NOT rows here: their sets come from the
    // type's published property reference, which is also what words their refusal
    // ([`super::CONSTRAINED_PROPERTIES`]).
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["AttributeDefinitions", "AttributeType"],
        values: DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["KeySchema", "KeyType"],
        values: DYNAMODB_KEY_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "KeySchema", "KeyType"],
        values: DYNAMODB_KEY_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["LocalSecondaryIndexes", "KeySchema", "KeyType"],
        values: DYNAMODB_KEY_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "Projection", "ProjectionType"],
        values: DYNAMODB_PROJECTION_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["LocalSecondaryIndexes", "Projection", "ProjectionType"],
        values: DYNAMODB_PROJECTION_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["StreamSpecification", "StreamViewType"],
        values: DYNAMODB_STREAM_VIEW_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["SSESpecification", "SSEType"],
        values: DYNAMODB_SSE_TYPE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["KinesisStreamSpecification", "ApproximateCreationDateTimePrecision"],
        values: DYNAMODB_CREATION_DATE_TIME_PRECISION_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["ImportSourceSpecification", "InputFormat"],
        values: DYNAMODB_INPUT_FORMAT_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["ImportSourceSpecification", "InputCompressionType"],
        values: DYNAMODB_INPUT_COMPRESSION_TYPE_VALUES,
    },
    // ...and WHICH KEYS the table's Contributor Insights reports on, which that type's schema
    // states the `enum` of on every `ContributorInsightsSpecification` it carries: the table's
    // own, and each secondary index's, every one of the latter nested inside the list its index
    // sits in.
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["ContributorInsightsSpecification", "Mode"],
        values: DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &[
            "GlobalSecondaryIndexes",
            "ContributorInsightsSpecification",
            "Mode",
        ],
        values: DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES,
    },
    EnumProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &[
            "LocalSecondaryIndexes",
            "ContributorInsightsSpecification",
            "Mode",
        ],
        values: DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES,
    },
    // The KIND OF SOURCE an `AWS::Redshift::EventSubscription` publishes events for, which its
    // schema states as an `enum` on the property of the resource itself
    // ([`REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES`]): a value outside the set names a kind
    // of source no handler of the type could be given, so the schema validation refuses it
    // before anything is asked of Amazon Redshift — which is what fails the RESOURCE and rolls
    // the stack back rather than leaving a subscription that service would have refused.
    EnumProperty {
        resource_type:
            crate::state::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION,
        property: &["SourceType"],
        values: REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES,
    },
];

/// The `enum`s the registry schema of `AWS::DynamoDB::Table` states for the members of its
/// property document, in the order that schema states each set's values.
///
/// These are the values of Amazon DynamoDB's own `ScalarAttributeType`, `KeyType`,
/// `ProjectionType`, `StreamViewType` and `SSEType` (`smithy_query(query="shape",
/// shape="ScalarAttributeType,KeyType,ProjectionType,StreamViewType,SSEType")` of the
/// `com-amazonaws-dynamodb-dynamodb-20120810` model), in each enum's declaration order, which is
/// the order a refusal lists them back in — since what the author has to act on is the set as
/// the schema publishes it. Every one of them is the enum the member the property is passed to
/// targets on `CreateTable`, so a value outside it is one that service would refuse and the
/// validation refuses it first.
pub const DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES: &[&str] = &["S", "N", "B"];
/// See [`DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES`].
pub const DYNAMODB_KEY_TYPE_VALUES: &[&str] = &["HASH", "RANGE"];
/// See [`DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES`].
pub const DYNAMODB_PROJECTION_TYPE_VALUES: &[&str] = &["ALL", "KEYS_ONLY", "INCLUDE"];
/// See [`DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES`].
pub const DYNAMODB_STREAM_VIEW_TYPE_VALUES: &[&str] = &[
    "NEW_IMAGE",
    "OLD_IMAGE",
    "NEW_AND_OLD_IMAGES",
    "KEYS_ONLY",
];
/// See [`DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES`].
pub const DYNAMODB_SSE_TYPE_VALUES: &[&str] = &["AES256", "KMS"];
/// The precision of the timestamp the table's Kinesis destination stamps a record with, which
/// that type's schema states the `enum` of on its `KinesisStreamSpecification` — the values of
/// DynamoDB's own `ApproximateCreationDateTimePrecision`, the enum
/// `EnableKinesisStreamingConfiguration` carries ("the values are either `MILLISECOND` or
/// `MICROSECOND`"), in that enum's declaration order.
pub const DYNAMODB_CREATION_DATE_TIME_PRECISION_VALUES: &[&str] = &["MILLISECOND", "MICROSECOND"];
/// The format of the data an import fills the table from, and the compression it arrives under,
/// which that type's schema states the `enum`s of on its `ImportSourceSpecification` — the
/// values of DynamoDB's own `InputFormat` ("valid values for `ImportFormat` are `CSV`,
/// `DYNAMODB_JSON` or `ION`") and `InputCompressionType` ("type of compression to be used on the
/// input coming from the imported table"), each in its enum's declaration order.
pub const DYNAMODB_INPUT_FORMAT_VALUES: &[&str] = &["DYNAMODB_JSON", "ION", "CSV"];
/// See [`DYNAMODB_INPUT_FORMAT_VALUES`].
pub const DYNAMODB_INPUT_COMPRESSION_TYPE_VALUES: &[&str] = &["GZIP", "ZSTD", "NONE"];
/// Which keys the table's Contributor Insights reports on, which that type's schema states the
/// `enum` of on its `ContributorInsightsSpecification` — the values of DynamoDB's own
/// `ContributorInsightsMode` (`smithy_query(query="shape", shape="ContributorInsightsMode")` of
/// the `com-amazonaws-dynamodb-dynamodb-20120810` model), in that enum's declaration order,
/// which is the order a refusal lists them back in.
pub const DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES: &[&str] =
    &["ACCESSED_AND_THROTTLED_KEYS", "THROTTLED_KEYS"];

/// The `enum` the registry schema of `AWS::InspectorV2::Filter` states for the action the
/// filter applies to the findings its criteria match, in the order that schema states them —
/// which is the order a refusal lists the set back in.
///
/// These are the values of Amazon Inspector's own `FilterAction` (`smithy_query(query="shape",
/// shape="FilterAction", model_path="services/service-com-amazonaws-inspector2-inspector2/\
/// smithy-model/com-amazonaws-inspector2-inspector2.json")`), the enum `CreateFilter$action`
/// targets: "Defines the action that is to be applied to the findings that match the filter",
/// which either leaves them alone or suppresses them — and setting it to the second "creates a
/// suppression rule".
pub const INSPECTORV2_FILTER_ACTION_VALUES: &[&str] = &["NONE", "SUPPRESS"];

/// The `enum` the registry schema of `AWS::InspectorV2::CodeSecurityScanConfiguration` states
/// for the level the configuration applies at, in the order that schema states them.
///
/// These are the values of that service's own `ConfigurationLevel` (`smithy_query(query="shape",
/// shape="ConfigurationLevel")` of the same model), the enum
/// `CreateCodeSecurityScanConfiguration$level` targets: "The security level for the scan
/// configuration" is either the organization or the single account.
pub const INSPECTORV2_CONFIGURATION_LEVEL_VALUES: &[&str] = &["ORGANIZATION", "ACCOUNT"];

/// The `enum` the registry schema of
/// `AWS::ARCZonalShift::AutoshiftObserverNotificationStatus` states for the setting a
/// declaration puts in force: the OPTED-IN value alone.
///
/// Narrower than ARC's own `AutoshiftObserverNotificationStatus`, which is
/// `ENABLED | DISABLED` (`smithy_query(query="shape",
/// shape="AutoshiftObserverNotificationStatus",
/// model_path="services/service-com-amazonaws-arczonalshift-percdataplane/smithy-model/\
/// com-amazonaws-arczonalshift-percdataplane.json")`), because the RESOURCE is the account's
/// opt-in: a declaration stating the un-opted-in value would describe a resource that leaves
/// the account exactly as it was, and what takes the account back there is the resource's
/// DELETION ([`crate::state::provisioner::arc_zonal_shift`]). So the type's schema states one
/// value, and the schema validation refuses the other before anything is asked of ARC.
///
/// Read from the recorded validation result of an
/// `AWS::ARCZonalShift::AutoshiftObserverNotificationStatus` whose `Status` is the un-opted-in
/// value (in the behavioral corpus `simparity-behavioral-aws-v1`, check
/// `arc-zonal-shift__cloudformation.deploy-arc-zonal-shift-autoshift-observer-notification-\
/// status-invalid-status-rejected`, whose `PROPERTY_VALIDATION` result reads `DISABLED is not
/// a valid enum value. Supported values: [ENABLED]` at `/Resources/<logical id>/Properties/\
/// Status`).
pub const ARC_OBSERVER_NOTIFICATION_STATUS_VALUES: &[&str] = &["ENABLED"];

/// The `enum` the registry schema of `AWS::ARCZonalShift::ZonalAutoshiftConfiguration` states
/// for the status authorising ARC to shift traffic away for the resource, in the order that
/// schema states them — which is the order a refusal lists the set back in.
///
/// These are the values of ARC's own `ZonalAutoshiftStatus` (`smithy_query(query="shape",
/// shape="ZonalAutoshiftStatus",
/// model_path="services/service-com-amazonaws-arczonalshift-percdataplane/smithy-model/\
/// com-amazonaws-arczonalshift-percdataplane.json")`), in that enum's declaration order: BOTH
/// of them, unlike the account setting above, because a resource whose practice runs are
/// configured while autoshift is `DISABLED` is a state ARC holds and this type describes —
/// "practice runs must be configured for zonal autoshift to be enabled", not the other way
/// about.
///
/// The `Type` of a practice run configuration's control conditions has no row: ARC's own
/// `ControlConditionType` states one value (`CLOUDWATCH`), and what a declaration states for it
/// is left to that service, which is the authority on an alarm it cannot read.
pub const ARC_ZONAL_AUTOSHIFT_STATUS_VALUES: &[&str] = &["ENABLED", "DISABLED"];

/// The `enum`s the registry schema of `AWS::Kinesis::Stream` states for its
/// `RecordDistributionStrategy` and for the `StreamMode` of its `StreamModeDetails`, each in the
/// order that schema states them — which is the order a refusal lists the set back in.
///
/// These are the values of Amazon Kinesis Data Streams' own `RecordDistributionStrategy` and
/// `StreamMode` (`smithy_query(query="shape", shape="RecordDistributionStrategy,StreamMode",
/// model_path="services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/\
/// com-amazonaws-kinesis-kinesis-20131202.json")`), in each enum's declaration order: the
/// strategy is either the service's own placement or the caller's partition key, and the
/// capacity mode either provisioned shards or on-demand.
pub const KINESIS_RECORD_DISTRIBUTION_STRATEGY_VALUES: &[&str] = &["AUTO", "USER_PARTITION_KEY"];
/// See [`KINESIS_RECORD_DISTRIBUTION_STRATEGY_VALUES`].
pub const KINESIS_STREAM_MODE_VALUES: &[&str] = &["PROVISIONED", "ON_DEMAND"];

/// The `enum`s the registry schemas of `AWS::MediaPackageV2::Channel` and
/// `AWS::MediaPackageV2::OriginEndpoint` state for the properties above, each in the order that
/// schema states them — which is the order a refusal lists the set back in.
///
/// These are the values of AWS Elemental MediaPackage v2's own `InputType`,
/// `OutputLockingMode`, `ContainerType`, `UriSeparator` and `StreamNameOutputMode`
/// (`smithy_query(query="shape",
/// shape="InputType,OutputLockingMode,ContainerType,UriSeparator,StreamNameOutputMode",
/// model_path="services/service-com-amazonaws-mediapackagev2-mediapackagev2/smithy-model/\
/// com-amazonaws-mediapackagev2-mediapackagev2.json")`), in each enum's declaration order.
///
/// The enum members NESTED inside an endpoint's `Segment` structure — the SCTE filters, the
/// output timestamp mode, the encryption method and presets — have no row: the set each of them
/// is held to is not one this stage knows from the type's schema, so they are left to the
/// service that owns the endpoint, which validates them against the same enums.
pub const MEDIAPACKAGEV2_INPUT_TYPE_VALUES: &[&str] = &["HLS", "CMAF", "MULTIVIEW"];
pub const MEDIAPACKAGEV2_OUTPUT_LOCKING_MODE_VALUES: &[&str] =
    &["EPOCH_LOCKED", "NON_EPOCH_LOCKED"];
pub const MEDIAPACKAGEV2_CONTAINER_TYPE_VALUES: &[&str] = &["TS", "CMAF", "ISM"];
pub const MEDIAPACKAGEV2_URI_SEPARATOR_VALUES: &[&str] = &["UNDERSCORE", "HYPHEN"];
pub const MEDIAPACKAGEV2_STREAM_NAME_OUTPUT_MODE_VALUES: &[&str] = &["INDEX", "PASSTHROUGH_NAME"];

/// The `enum` the registry schema of `AWS::ApiGateway::UsagePlanKey` states for the kind of key
/// an association puts in a plan.
///
/// An API key is the only kind of key a usage plan meters: `CreateUsagePlanKey$keyType` is "the
/// type of a UsagePlanKey resource for a plan customer", and that type's entry in the "AWS
/// resource and property types reference" publishes `API_KEY` as the one allowed value of
/// `KeyType`, which is the `enum` its schema states.
pub const APIGATEWAY_USAGE_PLAN_KEY_TYPE_VALUES: &[&str] = &["API_KEY"];

/// The `enum` the registry schema of `AWS::ApiGateway::UsagePlan` states for the time period its
/// quota applies over, in the order that schema states them.
///
/// These are the values of API Gateway's own `QuotaPeriodType`
/// (`smithy_query(query="shape", shape="QuotaPeriodType")`), which is what
/// `QuotaSettings$period` documents: "the time period in which the limit applies. Valid values
/// are "DAY", "WEEK" or "MONTH"" — the order a refusal lists the set back in.
pub const APIGATEWAY_QUOTA_PERIOD_VALUES: &[&str] = &["DAY", "WEEK", "MONTH"];

/// The `enum` the registry schema of `AWS::AppSync::SourceApiAssociation` states for the
/// `MergeType` of its merge configuration, in the order that schema states them.
///
/// These are the values of AppSync's own `MergeType` (`smithy_query(query="shape",
/// shape="MergeType")` of the `appsync` model), the enum `SourceApiAssociationConfig$mergeType`
/// targets: "valid merge types are MANUAL_MERGE (default) and AUTO_MERGE". The type's schema
/// states them in the order below, which is the order a refusal lists the set back in.
pub const APPSYNC_MERGE_TYPE_VALUES: &[&str] = &["AUTO_MERGE", "MANUAL_MERGE"];

/// The `enum` the registry schema of `AWS::Personalize::Dataset` states for the KIND of data a
/// dataset holds, in the order that schema states them.
///
/// Amazon Personalize keys a dataset inside its group by its type — "a dataset group can
/// contain at most three datasets, one for each type of dataset" — and `CreateDataset$datasetType`
/// documents the set: "one of the following (case insensitive) values: Interactions, Items,
/// Users, Actions, Action_Interactions". What a TEMPLATE of this type may declare is narrower,
/// and case-SENSITIVE: the type's schema states the three below, so a declaration naming any
/// other value — including another casing of one of them — is refused by the schema validation
/// before anything is asked of that service, and the set a refusal lists back is this one.
pub const PERSONALIZE_DATASET_TYPE_VALUES: &[&str] = &["Interactions", "Items", "Users"];

/// The `enum` the registry schema of `AWS::Redshift::EventSubscription` states for the KIND OF
/// SOURCE a subscription publishes events for, in the order that schema states them.
///
/// These are the values of Amazon Redshift's own `SourceType`
/// (`smithy_query(query="shape", shape="SourceType")` of the
/// `com-amazonaws-redshift-redshiftserviceversion20121201` model), which is the enum
/// `CreateEventSubscription$SourceType` targets — "the type of source that will be generating
/// the events" — so a value outside it is one that service would refuse and the validation
/// refuses it first. The order below is that enum's declaration order, which is the order a
/// refusal lists the set back in, since what the author has to act on is the set as the schema
/// publishes it.
///
/// The type's other properties carry no row: Amazon Redshift types the categories a
/// subscription is scoped to and the severity it publishes as plain strings rather than enums
/// of its own, so the values they admit are left to the service that owns the resource, which
/// is the stance the module docs state for a property this emulator knows no stated set for.
pub const REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES: &[&str] = &[
    "cluster",
    "cluster-parameter-group",
    "cluster-security-group",
    "cluster-snapshot",
    "scheduled-action",
];

/// Every failure a resource's values earn against the sets its type's schema states
/// ([`ENUM_PROPERTIES`]): one per ROW the declaration breaks, in the order the catalogue states
/// them, and within a row the first value outside the set in the order the declaration states
/// them; empty for a type with no row, for a property the declaration does not carry, and for
/// every value the schema admits.
///
/// Each row is a condition of the schema in its own right, so a document breaking two of them
/// is refused with the two errors they are ([`super::resource_failures`] says why).
///
/// A row's chain of members is walked by the ONE walk of this stage that steps a property
/// document down a chain of members over every element of every list it passes through
/// ([`super::judged_at`]), so a value the schema states the `enum` on is judged wherever the
/// declaration states it — in a list of values, in a member of the elements of a list of
/// structures — and the path reported is that value's own pointer, element indices included. A
/// chain that runs into a value no member can be read off judges nothing, the same reading an
/// absent member gets, since neither is a value of the set.
///
/// Only TEXT is judged, for the reason the module docs give: a value that is not text is no
/// value of the set either way, so it is passed over while every value the chain names keeps
/// its own place.
pub(super) fn values_outside_their_enums(resource: &StoredResource) -> Vec<PropertyFailure> {
    ENUM_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .filter_map(|row| {
            let (at, rejected) = super::judged_at(&resource.properties, row.property)
                .into_iter()
                .filter_map(|(at, declared)| declared.as_str().map(|value| (at, value)))
                .find(|(_, value)| !row.values.contains(value))?;
            let at: Vec<&str> = at.iter().map(String::as_str).collect();
            Some(PropertyFailure {
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                reason: enum_failure_reason(
                    super::reported_value(&resource.resource_type, rejected),
                    row.values,
                ),
                path: member_path(&resource.logical_id, &at),
            })
        })
        .collect()
}

/// How the schema validator reports a value outside the set its property's schema states:
/// fixed text around the value that was judged and the values the property admits.
///
/// Both variable parts are what was judged — the set is the one its property is held to
/// ([`ENUM_PROPERTIES`]) and the value the declaration's own, as far as a failure of this stage
/// may say it ([`super::reported_value`]) — and the value is named, as it is for a value
/// outside its pattern, because a rejected value is only actionable beside the set it had to be
/// in.
pub fn enum_failure_reason(value: &str, values: &[&str]) -> String {
    format!(
        "{value} is not a valid enum value. Supported values: [{}]",
        values.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::{json, Value};
    use ::std::collections::BTreeMap;

    /// One declared resource of `resource_type` carrying `properties`.
    fn declared(logical_id: &str, resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: logical_id.to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: format!("{logical_id}-physical"),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The type whose rows the table below is about.
    const PRINCIPAL_PERMISSIONS: &str =
        crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PRINCIPAL_PERMISSIONS;

    /// The type whose nested row the table below is also about.
    const SOURCE_API_ASSOCIATION: &str = crate::state::template::APPSYNC_SOURCE_API_ASSOCIATION;

    /// The type whose row the table below judges inside the ELEMENTS of a nested list.
    const FLOW: &str = crate::state::template::BEDROCK_FLOW;

    /// The two Amazon Bedrock Data Automation types the table below holds to their schemas'
    /// sets.
    const BLUEPRINT: &str = crate::state::template::BEDROCK_BLUEPRINT;
    const PROJECT: &str = crate::state::template::BEDROCK_DATA_AUTOMATION_PROJECT;

    /// The SageMaker AI Studio domain whose every schema-stated set the table below judges, one
    /// of them on a member nested inside a structured property.
    const DOMAIN: &str = crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN;

    /// The Amazon Redshift event notification subscription whose schema-stated KIND OF SOURCE the
    /// table below judges, a property of the resource itself.
    const EVENT_SUBSCRIPTION: &str =
        crate::state::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION;

    /// One row of the table: the case, the type declared, its property document, and the
    /// `(catalogue chain, pointer under the property document, value)` the stage must report —
    /// the pointer carrying the index of every element the chain stepped through — or `None`
    /// where every judged value is one the schema admits.
    type EnumRow<'a> = (
        &'a str,
        &'a str,
        Value,
        Option<(&'a [&'a str], &'a str, &'a str)>,
    );

    /// RULE: a value outside the set its type's schema states for the property fails the
    /// validation, quoting that value and that set at the path of the member that carries it,
    /// and a value the set admits does not — in a list-valued property, element by element,
    /// for a member nested inside a structured property, at that member's own path, and for
    /// one nested inside the elements of a list, at that element's own index.
    ///
    /// The rows span what the rule generalises over: which property carries the value, how
    /// deep in the declaration it sits, whether the chain steps through a list and where in
    /// that list the value sits, how many values the list carries, values the set admits
    /// (including ones the report that led here did not cite), the forms a value can take, and
    /// a type the catalogue holds no row for.
    #[test]
    fn a_value_outside_its_schemas_enum_fails_the_validation() {
        let rows: &[EnumRow] = &[
            (
                "the only permission granted is not one of them",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["NOT_A_PERMISSION"]}),
                Some((&["Permissions"], "Permissions/0", "NOT_A_PERMISSION")),
            ),
            (
                "the second of three is not one of them",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["SELECT", "WRITE", "DESCRIBE"]}),
                Some((&["Permissions"], "Permissions/1", "WRITE")),
            ),
            (
                "a permission that differs from one of them only in case",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["describe"]}),
                Some((&["Permissions"], "Permissions/0", "describe")),
            ),
            (
                "the grant-option list carries one that is not",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["SELECT"],
                       "PermissionsWithGrantOption": ["SELECT", "GRANT"]}),
                Some((
                    &["PermissionsWithGrantOption"],
                    "PermissionsWithGrantOption/1",
                    "GRANT",
                )),
            ),
            (
                "every value the set admits, in both lists",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": LAKEFORMATION_PERMISSIONS_VALUES,
                       "PermissionsWithGrantOption": LAKEFORMATION_PERMISSIONS_VALUES}),
                None,
            ),
            (
                "a value the set admits that the report leading here did not cite",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["DATA_LOCATION_ACCESS", "GRANT_WITH_LF_TAG_EXPRESSION"]}),
                None,
            ),
            (
                // A value the OWNING API's enum carries and this type's schema does not: the
                // schema is what a declaration is held to, so it is refused like any other
                // value outside the set.
                "a permission the API has added since the type's schema was published",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": ["SELECT", "SUPER_USER"]}),
                Some((&["Permissions"], "Permissions/1", "SUPER_USER")),
            ),
            (
                "an empty list, which carries no value to judge",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": []}),
                None,
            ),
            (
                "a list carrying an element that is not text",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": [{"Fn::ImportValue": "Granted"}]}),
                None,
            ),
            (
                "a list whose first element is not text and whose second is rejected",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": [{"Fn::ImportValue": "Granted"}, "NOT_A_PERMISSION"]}),
                Some((&["Permissions"], "Permissions/1", "NOT_A_PERMISSION")),
            ),
            (
                "a property reading a value that has not landed yet",
                PRINCIPAL_PERMISSIONS,
                json!({"Permissions": Value::Null}),
                None,
            ),
            (
                "a type this stage knows no value set of",
                crate::state::provisioner::lake_formation_permissions::LAKEFORMATION_PERMISSIONS,
                json!({"Permissions": ["NOT_A_PERMISSION"]}),
                None,
            ),
            (
                "a nested member carrying a value the schema does not state",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"MergeType": "NOT_A_MERGE_TYPE"}}),
                Some((
                    &["SourceApiAssociationConfig", "MergeType"],
                    "SourceApiAssociationConfig/MergeType",
                    "NOT_A_MERGE_TYPE",
                )),
            ),
            (
                // Each value the set admits, including the one the report leading here did
                // not cite.
                "a nested member carrying the default the schema states",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"MergeType": "MANUAL_MERGE"}}),
                None,
            ),
            (
                "a nested member carrying the other value the schema states",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"MergeType": "AUTO_MERGE"}}),
                None,
            ),
            (
                "a nested member spelled in the owning API's own casing",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"MergeType": "auto_merge"}}),
                Some((
                    &["SourceApiAssociationConfig", "MergeType"],
                    "SourceApiAssociationConfig/MergeType",
                    "auto_merge",
                )),
            ),
            (
                "a declaration stating the structure but not the nested member",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {}}),
                None,
            ),
            (
                "a declaration stating none of the structure the member sits in",
                SOURCE_API_ASSOCIATION,
                json!({"Description": "no merge configuration at all"}),
                None,
            ),
            (
                "a structure the declaration states as an unevaluated expression",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"Fn::ImportValue": "Config"}}),
                None,
            ),
            (
                "a nested member whose value is not text",
                SOURCE_API_ASSOCIATION,
                json!({"SourceApiAssociationConfig": {"MergeType": {"Ref": "Merge"}}}),
                None,
            ),
            // The chain steps THROUGH a list: the judged member sits inside the elements of a
            // list nested in a structured property, so the pointer carries that element's
            // index.
            (
                "the only node of a flow is of a kind the schema does not state",
                FLOW,
                json!({"Definition": {"Nodes": [{"Name": "N", "Type": "BogusType"}]}}),
                Some((
                    &["Definition", "Nodes", "Type"],
                    "Definition/Nodes/0/Type",
                    "BogusType",
                )),
            ),
            (
                "the second node of a flow is of a kind the schema does not state",
                FLOW,
                json!({"Definition": {"Nodes": [
                    {"Name": "In", "Type": "Input"},
                    {"Name": "Out", "Type": "BogusType"},
                ]}}),
                Some((
                    &["Definition", "Nodes", "Type"],
                    "Definition/Nodes/1/Type",
                    "BogusType",
                )),
            ),
            (
                "a node kind differing from one the schema states only in case",
                FLOW,
                json!({"Definition": {"Nodes": [
                    {"Name": "In", "Type": "Input"},
                    {"Name": "Out", "Type": "output"},
                ]}}),
                Some((
                    &["Definition", "Nodes", "Type"],
                    "Definition/Nodes/1/Type",
                    "output",
                )),
            ),
            (
                // Kinds the set admits that the report leading here did not cite.
                "nodes of kinds the schema states, late in the set",
                FLOW,
                json!({"Definition": {"Nodes": [
                    {"Name": "A", "Type": "LoopController"},
                    {"Name": "B", "Type": "InlineCode"},
                    {"Name": "C", "Type": "Agent"},
                    {"Name": "D", "Type": "Storage"},
                ]}}),
                None,
            ),
            (
                "a definition stating no node at all",
                FLOW,
                json!({"Definition": {"Nodes": []}}),
                None,
            ),
            (
                "a node stating no kind",
                FLOW,
                json!({"Definition": {"Nodes": [{"Name": "N"}]}}),
                None,
            ),
            (
                "a node whose kind has not landed yet",
                FLOW,
                json!({"Definition": {"Nodes": [{"Name": "N", "Type": {"Ref": "Kind"}}]}}),
                None,
            ),
            (
                "a declaration stating no definition at all",
                FLOW,
                json!({"Name": "a flow with no definition"}),
                None,
            ),
            (
                "a definition the declaration states as an unevaluated expression",
                FLOW,
                json!({"Definition": {"Fn::ImportValue": "Definition"}}),
                None,
            ),
            (
                "a node list the declaration states as a single structure",
                FLOW,
                json!({"Definition": {"Nodes": {"Name": "N", "Type": "BogusType"}}}),
                Some((
                    &["Definition", "Nodes", "Type"],
                    "Definition/Nodes/Type",
                    "BogusType",
                )),
            ),
            // The Amazon Bedrock Data Automation rows: a property of the resource itself, over
            // each of the four sets those two types' schemas state.
            (
                "a blueprint whose kind of content the schema does not state",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": "SPREADSHEET", "Schema": "{}"}),
                Some((&["Type"], "Type", "SPREADSHEET")),
            ),
            (
                "a blueprint kind differing from one the schema states only in case",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": "document", "Schema": "{}"}),
                Some((&["Type"], "Type", "document")),
            ),
            (
                // Values the set admits that the report leading here did not cite.
                "a blueprint of the last kind the schema states",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": "VIDEO", "Schema": "{}"}),
                None,
            ),
            (
                "a blueprint of a kind the schema states, in a stage it states",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": "AUDIO", "BlueprintStage": "DEVELOPMENT",
                       "Schema": "{}"}),
                None,
            ),
            (
                "a blueprint in a stage the schema does not state",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": "IMAGE", "BlueprintStage": "DRAFT",
                       "Schema": "{}"}),
                Some((&["BlueprintStage"], "BlueprintStage", "DRAFT")),
            ),
            (
                "a blueprint stating no kind at all",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Schema": "{}"}),
                None,
            ),
            (
                "a blueprint whose kind has not landed yet",
                BLUEPRINT,
                json!({"BlueprintName": "B", "Type": {"Ref": "Kind"}, "Schema": "{}"}),
                None,
            ),
            (
                "a project in a stage the schema does not state",
                PROJECT,
                json!({"ProjectName": "P", "ProjectStage": "PRODUCTION"}),
                Some((&["ProjectStage"], "ProjectStage", "PRODUCTION")),
            ),
            (
                "a project of a kind of inference the schema does not state",
                PROJECT,
                json!({"ProjectName": "P", "ProjectType": "BATCH"}),
                Some((&["ProjectType"], "ProjectType", "BATCH")),
            ),
            (
                "a project in a stage and of a kind the schema states",
                PROJECT,
                json!({"ProjectName": "P", "ProjectStage": "LIVE", "ProjectType": "SYNC"}),
                None,
            ),
            // The `AWS::SageMaker::Domain` rows: every member of that type's property document
            // whose set its schema states, judged where the declaration states it — four
            // properties of the resource itself and one nested inside its settings structure.
            (
                "a domain whose network access the schema does not state",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": "BadAccessType"}),
                Some((
                    &["AppNetworkAccessType"],
                    "AppNetworkAccessType",
                    "BadAccessType",
                )),
            ),
            (
                "a network access differing from one the schema states only in case",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": "vpconly"}),
                Some((&["AppNetworkAccessType"], "AppNetworkAccessType", "vpconly")),
            ),
            (
                // Both values that set admits, the second the one the report leading here did
                // not cite.
                "a domain whose apps are confined to its VPC",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": "VpcOnly"}),
                None,
            ),
            (
                "a domain whose apps reach the internet directly",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": "PublicInternetOnly"}),
                None,
            ),
            (
                "a domain stating no network access at all",
                DOMAIN,
                json!({"AuthMode": "IAM", "VpcId": "vpc-00000000000000042"}),
                None,
            ),
            (
                "a domain whose network access has not landed yet",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": {"Ref": "Access"}}),
                None,
            ),
            (
                "a domain whose security-group management the schema does not state",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppSecurityGroupManagement": "Managed"}),
                Some((
                    &["AppSecurityGroupManagement"],
                    "AppSecurityGroupManagement",
                    "Managed",
                )),
            ),
            (
                "a domain whose home file system creation the schema does not state",
                DOMAIN,
                json!({"AuthMode": "IAM", "HomeEfsFileSystemCreation": "DISABLED"}),
                Some((
                    &["HomeEfsFileSystemCreation"],
                    "HomeEfsFileSystemCreation",
                    "DISABLED",
                )),
            ),
            (
                "a domain whose tag propagation the schema does not state",
                DOMAIN,
                json!({"AuthMode": "IAM", "TagPropagation": "Enabled"}),
                Some((&["TagPropagation"], "TagPropagation", "Enabled")),
            ),
            (
                "a domain whose settings carry an identity configuration the schema does not \
                 state",
                DOMAIN,
                json!({"AuthMode": "IAM", "DomainSettings": {
                    "SecurityGroupIds": ["sg-00000000000000042"],
                    "ExecutionRoleIdentityConfig": "USER_PROFILE_ARN",
                }}),
                Some((
                    &["DomainSettings", "ExecutionRoleIdentityConfig"],
                    "DomainSettings/ExecutionRoleIdentityConfig",
                    "USER_PROFILE_ARN",
                )),
            ),
            (
                "a domain stating every one of those members inside the sets its schema states",
                DOMAIN,
                json!({"AuthMode": "IAM", "AppNetworkAccessType": "VpcOnly",
                       "AppSecurityGroupManagement": "Customer",
                       "HomeEfsFileSystemCreation": "Disabled", "TagPropagation": "DISABLED",
                       "DomainSettings": {"ExecutionRoleIdentityConfig": "USER_PROFILE_NAME"}}),
                None,
            ),
            // The Amazon Redshift event-subscription rows: the kind of source the subscription
            // publishes events for, a property of the resource itself.
            (
                "a subscription whose kind of source the schema does not state",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": "not-a-real-source-type"}),
                Some((&["SourceType"], "SourceType", "not-a-real-source-type")),
            ),
            (
                "a kind of source differing from one the schema states only in case",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": "Cluster"}),
                Some((&["SourceType"], "SourceType", "Cluster")),
            ),
            (
                // Another service's spelling of the same idea: the set is this type's own.
                "a kind of source another service's subscriptions state",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": "db-instance"}),
                Some((&["SourceType"], "SourceType", "db-instance")),
            ),
            (
                // Values the set admits that the report leading here did not cite.
                "a subscription scoped to the last kind of source the schema states",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": "scheduled-action"}),
                None,
            ),
            (
                "a subscription scoped to a kind of source in the middle of the set",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": "cluster-security-group"}),
                None,
            ),
            (
                "a subscription stating no kind of source at all",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "EventCategories": ["monitoring"]}),
                None,
            ),
            (
                "a subscription whose kind of source has not landed yet",
                EVENT_SUBSCRIPTION,
                json!({"SubscriptionName": "S", "SourceType": {"Ref": "Source"}}),
                None,
            ),
        ];
        for (case, resource_type, properties, reported) in rows {
            let resources = vec![declared("R", resource_type, properties.clone())];
            let failed = super::super::failure(&resources);
            let expected = reported.map(|(property, at, value)| {
                let values = ENUM_PROPERTIES
                    .iter()
                    .find(|row| row.resource_type == *resource_type && row.property == property)
                    .map(|row| row.values)
                    .unwrap_or_default();
                (
                    enum_failure_reason(value, values),
                    format!("/Resources/R/Properties/{at}"),
                )
            });
            assert_eq!(
                failed
                    .as_ref()
                    .map(|failure| (failure.reason.clone(), failure.path.clone())),
                expected,
                "case {case:?}: expected the failure {expected:?}, got {failed:?}"
            );
        }
    }
}
