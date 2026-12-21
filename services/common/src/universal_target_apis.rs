// SPDX-License-Identifier: CC0-1.0

//! The APIs a UNIVERSAL target may name, per AWS SDK service: which operations
//! a service has, which of them only READ, which of them the service serves
//! SYNCHRONOUSLY, and the members an operation's input requires.
//!
//! Several services take a target that names an API OPERATION rather than a
//! resource — EventBridge's subscriber, EventBridge Scheduler's universal
//! target, Step Functions' AWS SDK integration — all written the same way,
//! `arn:<partition>:<service namespace>:::aws-sdk:<sdk service>:<apiAction>`.
//! Each of those services validates the pair when the target is WRITTEN, so
//! each needs the same facts about the CALLED service, and none of them is
//! a fact of the calling service's own model. They are stated here once.
//!
//! Which WIRE facts a call to one of those services is made with — its endpoint,
//! its signing name, its protocol and the spelling its model gives a member — is
//! the other half of this, stated in the AWS SDK integration family of AWS Step
//! Functions (`state::integration::APIS`, resolved through
//! `state::integration::aws_sdk_call`) because that is the service that MAKES
//! the call. Nothing here makes one: this answers only what a caller validating
//! a written target asks, which is what that table does not hold.
//!
//! It is a LIST rather than a rule because each entry's facts are the called
//! service's own model's, which no crate here can read at runtime: every entry
//! states the model it was read from. A service with NO entry is one this slice
//! knows no APIs for, and nothing is claimed about it — AWS's universal targets
//! span "over 6,000 API operations across more than 270 services", so a service
//! absent from this table is still a service, and a caller refusing a target for
//! it would refuse one the service accepts.
//!
//! Names are compared case-insensitively: a model names an operation in upper
//! camel case (`GetItem`) and a universal target's ARN spells the same action in
//! lower camel case (`getItem`), so one list serves both spellings.

/// One service's APIs, as that service's own model declares them.
#[derive(Debug, Clone, Copy)]
pub struct ServiceApis {
    /// The SDK service name a universal target's ARN names the service by.
    pub service: &'static str,
    /// Every operation the service models, in the model's own spelling.
    pub operations: &'static [&'static str],
    /// The operations of [`Self::operations`] whose only effect is their own
    /// ANSWER: they report the state of a resource and change none of it.
    ///
    /// Stated per operation rather than read off a name, because a model may
    /// mark none of them `@readonly` (Amazon DynamoDB's marks no operation) and
    /// because the spelling does not decide it either way: `ReceiveMessage` and
    /// `PurgeQueue` read like reads and both change the queue.
    pub read_only: &'static [&'static str],
    /// The members the INPUT of an operation requires, for the operations this
    /// slice holds that list for: each entry is an operation of
    /// [`Self::operations`] and the `@required` members of its input shape, in
    /// alphabetical order and under the spelling an AWS SDK REQUEST DOCUMENT keys
    /// a member by — the model's member name with its first character upper-cased
    /// (`agentSpaceId` is written `AgentSpaceId`) — because the input a target
    /// naming an API operation carries IS such a document rather than that
    /// operation's own wire body. A model that already spells its members that way
    /// is therefore stated verbatim. An operation with no entry is one whose
    /// required members this slice does not hold, and nothing is claimed about its
    /// input.
    ///
    /// EVERY required member of the operation's input belongs here, whatever
    /// binding its own protocol gives it: a request document is the whole request
    /// a caller states, so a member the operation sends in the URI path
    /// (`@httpLabel`), in the query string (`@httpQuery`) or in a header
    /// (`@httpHeader`) is carried in that document beside the ones that form the
    /// body, and the service that builds the call fills the binding from it.
    pub required_input: &'static [(&'static str, &'static [&'static str])],
}

impl ServiceApis {
    /// Whether this service has the operation `action`.
    #[must_use]
    pub fn names(&self, action: &str) -> bool {
        self.operations
            .iter()
            .any(|declared| declared.eq_ignore_ascii_case(action))
    }

    /// Whether `action` is one of this service's operations that only read.
    #[must_use]
    pub fn only_reads(&self, action: &str) -> bool {
        self.read_only
            .iter()
            .any(|declared| declared.eq_ignore_ascii_case(action))
    }

    /// The members `action`'s input requires, or `None` when this slice holds no
    /// required-member list for it.
    #[must_use]
    pub fn required_input_of(&self, action: &str) -> Option<&'static [&'static str]> {
        self.required_input
            .iter()
            .find(|(named, _)| named.eq_ignore_ascii_case(action))
            .map(|(_, required)| *required)
    }

    /// The members of `action`'s input that the request document `carried` does
    /// not carry, or `None` when it carries all of them — and for an operation
    /// this slice holds no required-member list for, about which nothing is
    /// claimed.
    ///
    /// The document is the request a caller WROTE, and a member of it is keyed by
    /// the name an AWS SDK REQUEST DOCUMENT gives that member — the spelling
    /// [`Self::required_input`] states — so the key is compared EXACTLY: a
    /// document that keys the same member as the invoked model spells it
    /// (`agentSpaceId` where the document's name is `AgentSpaceId`) carries no
    /// member of that request, which is why a target written with the invoked
    /// service's own wire spelling is reported missing the members it meant to
    /// state. The ACTION is still matched ignoring case, because a universal
    /// target's ARN names it in lower camel case and the model in upper camel
    /// case.
    ///
    /// The members come back in the order [`Self::required_input`] states them,
    /// which is the order the operation's own model declares them required in, so
    /// one missing set reads one way.
    #[must_use]
    pub fn missing_input_of(
        &self,
        action: &str,
        carried: &::serde_json::Map<String, ::serde_json::Value>,
    ) -> Option<Vec<&'static str>> {
        let required = self.required_input_of(action)?;
        let missing: Vec<&'static str> = required
            .iter()
            .copied()
            .filter(|member| !carried.contains_key(*member))
            .collect();
        (!missing.is_empty()).then_some(missing)
    }
}

/// The services this slice holds the APIs of.
pub const SERVICE_APIS: &[ServiceApis] = &[
    ServiceApis {
        service: "dynamodb",
        operations: DYNAMODB_OPERATIONS,
        read_only: DYNAMODB_READ_ONLY,
        required_input: DYNAMODB_REQUIRED_INPUT,
    },
    ServiceApis {
        service: "sqs",
        operations: SQS_OPERATIONS,
        read_only: SQS_READ_ONLY,
        required_input: SQS_REQUIRED_INPUT,
    },
    ServiceApis {
        service: "s3",
        operations: S3_OPERATIONS,
        read_only: S3_READ_ONLY,
        // No operation's required members are held for Amazon S3 yet, so
        // nothing is claimed about the input of one ([`ServiceApis::
        // required_input`]); stating them is a reading of that service's own
        // model, as each entry here is.
        required_input: &[],
    },
    ServiceApis {
        service: "securityagent",
        operations: SECURITYAGENT_OPERATIONS,
        read_only: SECURITYAGENT_READ_ONLY,
        required_input: SECURITYAGENT_REQUIRED_INPUT,
    },
    ServiceApis {
        service: "mq",
        operations: MQ_OPERATIONS,
        read_only: MQ_READ_ONLY,
        required_input: MQ_REQUIRED_INPUT,
    },
];

/// The APIs of the SDK service `service`, or `None` when this slice holds none
/// for it. The service name is compared case-insensitively, as a target's ARN
/// spells it.
#[must_use]
pub fn apis_of(service: &str) -> Option<&'static ServiceApis> {
    SERVICE_APIS
        .iter()
        .find(|entry| entry.service.eq_ignore_ascii_case(service))
}

/// `action` as the CALLED service's model declares it, when `service` serves that
/// operation SYNCHRONOUSLY: the call performs the work and answers with the
/// outcome of it, so that answer is the only place the outcome is reported.
/// `None` for every other pair.
///
/// A target naming an API operation is invoked ONE-WAY — the calling service
/// makes the call when the target is due and there is no caller of its own
/// waiting for an answer — so an operation of this kind would perform work
/// whose outcome nothing receives and which leaves nothing behind to read it
/// from afterwards, which is why a caller validating a WRITTEN target refuses
/// one ([`SYNCHRONOUS_APIS`]). It is the same question as
/// [`ServiceApis::only_reads`] asks about an operation that merely reports
/// state, and is a fact of the CALLED service's model just as that one is, so it
/// is stated here beside it.
///
/// What comes back is the operation the STATEMENT names rather than the text the
/// target was written with, because that is the name such a refusal reports: the
/// pair is matched case-insensitively, as every other name here is (a model
/// spells an operation `StartSyncExecution` and a target's ARN spells the same
/// action `startSyncExecution`), and the operation this list holds is the one
/// the called model declares.
#[must_use]
pub fn synchronous_api(service: &str, action: &str) -> Option<&'static str> {
    SYNCHRONOUS_APIS
        .iter()
        .find(|(named, synchronous)| {
            named.eq_ignore_ascii_case(service) && synchronous.eq_ignore_ascii_case(action)
        })
        .map(|(_, synchronous)| *synchronous)
}

/// The operations a service serves synchronously, so that the answer carries the
/// outcome of work the call itself performed.
///
/// It is a LIST rather than a rule for the reason the services' own APIs above
/// are one: the fact belongs to the CALLED service's model, which no crate here
/// can read at runtime, so every entry states what it was read from. An
/// operation with no entry is one nothing is claimed about — the spelling
/// decides nothing, and a pair absent from this list is left to the rules that
/// are about it.
const SYNCHRONOUS_APIS: &[(&str, &str)] = &[
    // "Starts a Synchronous Express state machine execution": its answer carries
    // the finished run's own `status`, `stopDate`, `output`, `error` and
    // `cause`, and its model binds it to the `sync-` host prefix the service
    // serves a waited call on — beside the asynchronous `StartExecution`, whose
    // answer is the started execution's ARN and start date and which leaves that
    // execution behind
    // (`smithy_query(query="operation",operation="StartSyncExecution,\
    // StartExecution")` on the AWS Step Functions model).
    ("sfn", "StartSyncExecution"),
];

/// Every operation Amazon DynamoDB models.
///
/// Source: the operations bound to the service shape of
/// `services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/
/// com-amazonaws-dynamodb-dynamodb-20120810.json`.
const DYNAMODB_OPERATIONS: &[&str] = &[
    "BatchExecuteStatement",
    "BatchGetItem",
    "BatchWriteItem",
    "CreateBackup",
    "CreateGlobalTable",
    "CreateTable",
    "DeleteBackup",
    "DeleteItem",
    "DeleteResourcePolicy",
    "DeleteTable",
    "DescribeBackup",
    "DescribeContinuousBackups",
    "DescribeContributorInsights",
    "DescribeEndpoints",
    "DescribeExport",
    "DescribeGlobalTable",
    "DescribeGlobalTableSettings",
    "DescribeImport",
    "DescribeKinesisStreamingDestination",
    "DescribeLimits",
    "DescribeTable",
    "DescribeTableReplicaAutoScaling",
    "DescribeTimeToLive",
    "DisableKinesisStreamingDestination",
    "EnableKinesisStreamingDestination",
    "ExecuteStatement",
    "ExecuteTransaction",
    "ExportTableToPointInTime",
    "GetItem",
    "GetResourcePolicy",
    "ImportTable",
    "ListBackups",
    "ListBulkOperations",
    "ListContributorInsights",
    "ListExports",
    "ListGlobalTables",
    "ListImports",
    "ListTables",
    "ListTagsOfResource",
    "PutItem",
    "PutResourcePolicy",
    "Query",
    "RestoreTableFromBackup",
    "RestoreTableToPointInTime",
    "Scan",
    "SearchVectors",
    "StartBulkPutItems",
    "TagResource",
    "TransactGetItems",
    "TransactWriteItems",
    "UntagResource",
    "UpdateContinuousBackups",
    "UpdateContributorInsights",
    "UpdateGlobalTable",
    "UpdateGlobalTableSettings",
    "UpdateItem",
    "UpdateKinesisStreamingDestination",
    "UpdateTable",
    "UpdateTableReplicaAutoScaling",
    "UpdateTimeToLive",
];

/// The Amazon DynamoDB operations whose only effect is their own answer: every
/// item, table, backup, export, import, insight, policy and tag READ, and the
/// two transactional and batch reads beside them. Each of the rest changes a
/// table, an item, a backup, a stream destination, a policy or a tag — including
/// the PartiQL ones (`ExecuteStatement`, `BatchExecuteStatement`,
/// `ExecuteTransaction`), whose statement may write.
const DYNAMODB_READ_ONLY: &[&str] = &[
    "BatchGetItem",
    "DescribeBackup",
    "DescribeContinuousBackups",
    "DescribeContributorInsights",
    "DescribeEndpoints",
    "DescribeExport",
    "DescribeGlobalTable",
    "DescribeGlobalTableSettings",
    "DescribeImport",
    "DescribeKinesisStreamingDestination",
    "DescribeLimits",
    "DescribeTable",
    "DescribeTableReplicaAutoScaling",
    "DescribeTimeToLive",
    "GetItem",
    "GetResourcePolicy",
    "ListBackups",
    "ListBulkOperations",
    "ListContributorInsights",
    "ListExports",
    "ListGlobalTables",
    "ListImports",
    "ListTables",
    "ListTagsOfResource",
    "Query",
    "Scan",
    "SearchVectors",
    "TransactGetItems",
];

/// The `@required` input members of the Amazon DynamoDB operations this slice
/// holds them for, alphabetically within each operation.
///
/// Source: each operation's input in the model named above.
const DYNAMODB_REQUIRED_INPUT: &[(&str, &[&str])] = &[
    ("BatchWriteItem", &["RequestItems"]),
    ("CreateTable", &["TableName"]),
    ("DeleteItem", &["Key", "TableName"]),
    ("DescribeTable", &["TableName"]),
    ("ExecuteStatement", &["Statement"]),
    ("GetItem", &["Key", "TableName"]),
    ("PutItem", &["Item", "TableName"]),
    ("Query", &["TableName"]),
    ("Scan", &["TableName"]),
    ("UpdateItem", &["Key", "TableName"]),
];

/// Every operation Amazon SQS models.
///
/// Source: the operations bound to the service shape of
/// `services/service-com-amazonaws-sqs-amazonsqs/smithy-model/
/// com-amazonaws-sqs-amazonsqs.json`.
const SQS_OPERATIONS: &[&str] = &[
    "AddPermission",
    "CancelMessageMoveTask",
    "ChangeMessageVisibility",
    "ChangeMessageVisibilityBatch",
    "CreateQueue",
    "DeleteMessage",
    "DeleteMessageBatch",
    "DeleteQueue",
    "GetQueueAttributes",
    "GetQueueUrl",
    "ListDeadLetterSourceQueues",
    "ListMessageMoveTasks",
    "ListQueueTags",
    "ListQueues",
    "PurgeQueue",
    "ReceiveMessage",
    "RemovePermission",
    "SendMessage",
    "SendMessageBatch",
    "SetQueueAttributes",
    "StartMessageMoveTask",
    "TagQueue",
    "UntagQueue",
];

/// The Amazon SQS operations whose only effect is their own answer: the two
/// queue lookups, the two listings and the tag read.
///
/// `ReceiveMessage` is NOT one — it starts a message's visibility timeout, so
/// what the next receiver sees depends on it — and neither is `PurgeQueue`,
/// which deletes every message the queue holds.
const SQS_READ_ONLY: &[&str] = &[
    "GetQueueAttributes",
    "GetQueueUrl",
    "ListDeadLetterSourceQueues",
    "ListMessageMoveTasks",
    "ListQueueTags",
    "ListQueues",
];

/// The `@required` input members of the Amazon SQS operations this slice holds
/// them for, alphabetically within each operation.
///
/// Source: each operation's input in the model named above.
const SQS_REQUIRED_INPUT: &[(&str, &[&str])] = &[
    ("SendMessage", &["MessageBody", "QueueUrl"]),
    ("SendMessageBatch", &["Entries", "QueueUrl"]),
];

/// Every operation Amazon S3 models.
///
/// Source: the operations bound to the service shape of
/// `services/service-com-amazonaws-s3-amazons3/smithy-model/
/// com-amazonaws-s3-amazons3.json`.
const S3_OPERATIONS: &[&str] = &[
    "AbortMultipartUpload",
    "CompleteMultipartUpload",
    "CopyObject",
    "CreateBucket",
    "CreateBucketMetadataConfiguration",
    "CreateBucketMetadataTableConfiguration",
    "CreateMultipartUpload",
    "CreateSession",
    "DeleteBucket",
    "DeleteBucketAnalyticsConfiguration",
    "DeleteBucketCors",
    "DeleteBucketEncryption",
    "DeleteBucketIntelligentTieringConfiguration",
    "DeleteBucketInventoryConfiguration",
    "DeleteBucketLifecycle",
    "DeleteBucketMetadataConfiguration",
    "DeleteBucketMetadataTableConfiguration",
    "DeleteBucketMetricsConfiguration",
    "DeleteBucketOwnershipControls",
    "DeleteBucketPolicy",
    "DeleteBucketReplication",
    "DeleteBucketTagging",
    "DeleteBucketWebsite",
    "DeleteObject",
    "DeleteObjectAnnotation",
    "DeleteObjectTagging",
    "DeleteObjects",
    "DeletePublicAccessBlock",
    "GetBucketAbac",
    "GetBucketAccelerateConfiguration",
    "GetBucketAcl",
    "GetBucketAnalyticsConfiguration",
    "GetBucketCors",
    "GetBucketEncryption",
    "GetBucketIntelligentTieringConfiguration",
    "GetBucketInventoryConfiguration",
    "GetBucketLifecycleConfiguration",
    "GetBucketLocation",
    "GetBucketLogging",
    "GetBucketMetadataConfiguration",
    "GetBucketMetadataTableConfiguration",
    "GetBucketMetricsConfiguration",
    "GetBucketNotificationConfiguration",
    "GetBucketOwnershipControls",
    "GetBucketPolicy",
    "GetBucketPolicyStatus",
    "GetBucketReplication",
    "GetBucketRequestPayment",
    "GetBucketTagging",
    "GetBucketVersioning",
    "GetBucketWebsite",
    "GetObject",
    "GetObjectAcl",
    "GetObjectAnnotation",
    "GetObjectAttributes",
    "GetObjectLegalHold",
    "GetObjectLockConfiguration",
    "GetObjectRetention",
    "GetObjectTagging",
    "GetObjectTorrent",
    "GetPublicAccessBlock",
    "HeadBucket",
    "HeadObject",
    "ListBucketAnalyticsConfigurations",
    "ListBucketIntelligentTieringConfigurations",
    "ListBucketInventoryConfigurations",
    "ListBucketMetricsConfigurations",
    "ListBuckets",
    "ListDirectoryBuckets",
    "ListMultipartUploads",
    "ListObjectAnnotations",
    "ListObjectVersions",
    "ListObjects",
    "ListObjectsV2",
    "ListParts",
    "PutBucketAbac",
    "PutBucketAccelerateConfiguration",
    "PutBucketAcl",
    "PutBucketAnalyticsConfiguration",
    "PutBucketCors",
    "PutBucketEncryption",
    "PutBucketIntelligentTieringConfiguration",
    "PutBucketInventoryConfiguration",
    "PutBucketLifecycleConfiguration",
    "PutBucketLogging",
    "PutBucketMetricsConfiguration",
    "PutBucketNotificationConfiguration",
    "PutBucketOwnershipControls",
    "PutBucketPolicy",
    "PutBucketReplication",
    "PutBucketRequestPayment",
    "PutBucketTagging",
    "PutBucketVersioning",
    "PutBucketWebsite",
    "PutObject",
    "PutObjectAcl",
    "PutObjectAnnotation",
    "PutObjectLegalHold",
    "PutObjectLockConfiguration",
    "PutObjectRetention",
    "PutObjectTagging",
    "PutPublicAccessBlock",
    "RenameObject",
    "RestoreObject",
    "SelectObjectContent",
    "UpdateBucketMetadataAnnotationTableConfiguration",
    "UpdateBucketMetadataInventoryTableConfiguration",
    "UpdateBucketMetadataJournalTableConfiguration",
    "UpdateObjectEncryption",
    "UploadPart",
    "UploadPartCopy",
    "WriteGetObjectResponse",
];

/// The Amazon S3 operations whose only effect is their own answer: every bucket
/// and object READ, every listing, the two existence checks and the object
/// query.
///
/// `CreateSession` is not one — it mints a session — and neither is
/// `RestoreObject` or `WriteGetObjectResponse`, whose names read like reads: the
/// first starts a restore and the second writes the answer of a transformed
/// GET. `SelectObjectContent` IS one: it runs a query over an object and
/// changes nothing.
const S3_READ_ONLY: &[&str] = &[
    "GetBucketAbac",
    "GetBucketAccelerateConfiguration",
    "GetBucketAcl",
    "GetBucketAnalyticsConfiguration",
    "GetBucketCors",
    "GetBucketEncryption",
    "GetBucketIntelligentTieringConfiguration",
    "GetBucketInventoryConfiguration",
    "GetBucketLifecycleConfiguration",
    "GetBucketLocation",
    "GetBucketLogging",
    "GetBucketMetadataConfiguration",
    "GetBucketMetadataTableConfiguration",
    "GetBucketMetricsConfiguration",
    "GetBucketNotificationConfiguration",
    "GetBucketOwnershipControls",
    "GetBucketPolicy",
    "GetBucketPolicyStatus",
    "GetBucketReplication",
    "GetBucketRequestPayment",
    "GetBucketTagging",
    "GetBucketVersioning",
    "GetBucketWebsite",
    "GetObject",
    "GetObjectAcl",
    "GetObjectAnnotation",
    "GetObjectAttributes",
    "GetObjectLegalHold",
    "GetObjectLockConfiguration",
    "GetObjectRetention",
    "GetObjectTagging",
    "GetObjectTorrent",
    "GetPublicAccessBlock",
    "HeadBucket",
    "HeadObject",
    "ListBucketAnalyticsConfigurations",
    "ListBucketIntelligentTieringConfigurations",
    "ListBucketInventoryConfigurations",
    "ListBucketMetricsConfigurations",
    "ListBuckets",
    "ListDirectoryBuckets",
    "ListMultipartUploads",
    "ListObjectAnnotations",
    "ListObjectVersions",
    "ListObjects",
    "ListObjectsV2",
    "ListParts",
    "SelectObjectContent",
];

/// Every operation Security Agent models.
///
/// Source: the operations bound to the service shape of
/// `services/service-com-amazonaws-securityagent-securityagent/smithy-model/
/// com-amazonaws-securityagent-securityagent.json`.
const SECURITYAGENT_OPERATIONS: &[&str] = &[
    "AddArtifact",
    "BatchCreateSecurityRequirements",
    "BatchDeleteCodeReviews",
    "BatchDeletePentests",
    "BatchDeleteSecurityRequirements",
    "BatchDeleteThreatModels",
    "BatchDisassociateFindingIssue",
    "BatchExportFindings",
    "BatchGetAgentSpaces",
    "BatchGetArtifactMetadata",
    "BatchGetCodeReviewJobTasks",
    "BatchGetCodeReviewJobs",
    "BatchGetCodeReviews",
    "BatchGetFindings",
    "BatchGetPentestJobTasks",
    "BatchGetPentestJobs",
    "BatchGetPentests",
    "BatchGetSecurityRequirements",
    "BatchGetTargetDomains",
    "BatchGetThreatModelJobTasks",
    "BatchGetThreatModelJobs",
    "BatchGetThreatModels",
    "BatchGetThreats",
    "BatchUpdateSecurityRequirements",
    "CreateAgentSpace",
    "CreateApplication",
    "CreateCodeReview",
    "CreateIntegration",
    "CreateMembership",
    "CreatePentest",
    "CreatePrivateConnection",
    "CreateSecurityRequirementPack",
    "CreateTargetDomain",
    "CreateThreat",
    "CreateThreatModel",
    "DeleteAgentSpace",
    "DeleteApplication",
    "DeleteArtifact",
    "DeleteIntegration",
    "DeleteMembership",
    "DeletePrivateConnection",
    "DeleteSecurityRequirementPack",
    "DeleteTargetDomain",
    "DescribePrivateConnection",
    "GetApplication",
    "GetArtifact",
    "GetIntegration",
    "GetSecurityRequirementPack",
    "ImportSecurityRequirements",
    "InitiateProviderRegistration",
    "ListActorMessages",
    "ListAgentSpaces",
    "ListApplications",
    "ListArtifacts",
    "ListCodeReviewJobTasks",
    "ListCodeReviewJobsForCodeReview",
    "ListCodeReviews",
    "ListDiscoveredEndpoints",
    "ListFindings",
    "ListIntegratedResources",
    "ListIntegrations",
    "ListMemberships",
    "ListPentestJobTasks",
    "ListPentestJobsForPentest",
    "ListPentests",
    "ListPrivateConnections",
    "ListSecurityRequirementPacks",
    "ListSecurityRequirements",
    "ListTagsForResource",
    "ListTargetDomains",
    "ListThreatModelJobTasks",
    "ListThreatModelJobs",
    "ListThreatModels",
    "ListThreats",
    "ResumePentestJob",
    "StartCodeRemediation",
    "StartCodeReviewJob",
    "StartPentestJob",
    "StartThreatModelJob",
    "StopCodeReviewJob",
    "StopPentestJob",
    "StopThreatModelJob",
    "TagResource",
    "UntagResource",
    "UpdateAgentSpace",
    "UpdateApplication",
    "UpdateCodeReview",
    "UpdateFinding",
    "UpdateIntegratedResources",
    "UpdateIntegration",
    "UpdatePentest",
    "UpdatePrivateConnectionCertificate",
    "UpdateSecurityRequirementPack",
    "UpdateTargetDomain",
    "UpdateThreat",
    "UpdateThreatModel",
    "VerifyTargetDomain",
];

/// The Security Agent operations whose only effect is their own answer: every
/// batch read of a record by id, every single-record read, the private-connection
/// description, the tag read and every listing.
///
/// Each of the rest changes an agent space, an application, a membership, an
/// artifact, an integration, a private connection, a requirement pack, a target
/// domain, a threat, a threat model, a code review, a pentest, a job or a
/// finding. `BatchExportFindings` is NOT one — it exports the findings it names to
/// the issue destination the request states — and neither is `VerifyTargetDomain`,
/// which performs a domain's verification and moves its status, nor
/// `InitiateProviderRegistration`, which starts a registration and mints the state
/// that carries it.
const SECURITYAGENT_READ_ONLY: &[&str] = &[
    "BatchGetAgentSpaces",
    "BatchGetArtifactMetadata",
    "BatchGetCodeReviewJobTasks",
    "BatchGetCodeReviewJobs",
    "BatchGetCodeReviews",
    "BatchGetFindings",
    "BatchGetPentestJobTasks",
    "BatchGetPentestJobs",
    "BatchGetPentests",
    "BatchGetSecurityRequirements",
    "BatchGetTargetDomains",
    "BatchGetThreatModelJobTasks",
    "BatchGetThreatModelJobs",
    "BatchGetThreatModels",
    "BatchGetThreats",
    "DescribePrivateConnection",
    "GetApplication",
    "GetArtifact",
    "GetIntegration",
    "GetSecurityRequirementPack",
    "ListActorMessages",
    "ListAgentSpaces",
    "ListApplications",
    "ListArtifacts",
    "ListCodeReviewJobTasks",
    "ListCodeReviewJobsForCodeReview",
    "ListCodeReviews",
    "ListDiscoveredEndpoints",
    "ListFindings",
    "ListIntegratedResources",
    "ListIntegrations",
    "ListMemberships",
    "ListPentestJobTasks",
    "ListPentestJobsForPentest",
    "ListPentests",
    "ListPrivateConnections",
    "ListSecurityRequirementPacks",
    "ListSecurityRequirements",
    "ListTagsForResource",
    "ListTargetDomains",
    "ListThreatModelJobTasks",
    "ListThreatModelJobs",
    "ListThreatModels",
    "ListThreats",
];

/// The `@required` input members of the Security Agent operations this slice holds
/// them for, alphabetically within each operation and in the SDK request
/// document's spelling of each ([`ServiceApis::required_input`]) — that model
/// spells its own members in lowerCamelCase (`agentSpaceId`), which such a
/// document keys under `AgentSpaceId`.
///
/// Source: each operation's input in the model named above.
const SECURITYAGENT_REQUIRED_INPUT: &[(&str, &[&str])] = &[
    ("BatchExportFindings", &["AgentSpaceId", "FindingIds", "IssueDestination"]),
    ("BatchGetAgentSpaces", &["AgentSpaceIds"]),
    ("BatchGetArtifactMetadata", &["AgentSpaceId", "ArtifactIds"]),
    ("BatchGetFindings", &["AgentSpaceId", "FindingIds"]),
    ("BatchGetTargetDomains", &["TargetDomainIds"]),
    ("CreateAgentSpace", &["Name"]),
    ("CreateMembership", &["AgentSpaceId", "ApplicationId", "MemberType", "MembershipId"]),
    ("CreateTargetDomain", &["TargetDomainName", "VerificationMethod"]),
    ("CreateThreat", &["AgentSpaceId", "ThreatJobId"]),
    ("CreateThreatModel", &["AgentSpaceId", "ServiceRole", "Title"]),
    ("DeleteAgentSpace", &["AgentSpaceId"]),
    ("DeleteApplication", &["ApplicationId"]),
    ("DeleteTargetDomain", &["TargetDomainId"]),
    ("DescribePrivateConnection", &["PrivateConnectionName"]),
    ("GetApplication", &["ApplicationId"]),
    ("GetArtifact", &["AgentSpaceId", "ArtifactId"]),
    ("GetIntegration", &["IntegrationId"]),
    ("GetSecurityRequirementPack", &["PackId"]),
    ("ListTagsForResource", &["ResourceArn"]),
    ("StartCodeRemediation", &["AgentSpaceId", "FindingIds"]),
    ("StartCodeReviewJob", &["AgentSpaceId", "CodeReviewId"]),
    ("StartPentestJob", &["AgentSpaceId", "PentestId"]),
    ("StartThreatModelJob", &["AgentSpaceId", "ThreatModelId"]),
    ("StopCodeReviewJob", &["AgentSpaceId", "CodeReviewJobId"]),
    ("StopPentestJob", &["AgentSpaceId", "PentestJobId"]),
    ("StopThreatModelJob", &["AgentSpaceId", "ThreatModelJobId"]),
    ("TagResource", &["ResourceArn", "Tags"]),
    ("UntagResource", &["ResourceArn", "TagKeys"]),
    ("UpdateAgentSpace", &["AgentSpaceId"]),
    ("UpdateApplication", &["ApplicationId"]),
    ("UpdateFinding", &["AgentSpaceId", "FindingId"]),
    ("UpdateTargetDomain", &["TargetDomainId", "VerificationMethod"]),
    ("UpdateThreat", &["AgentSpaceId", "ThreatId"]),
    ("VerifyTargetDomain", &["TargetDomainId"]),
];

/// Every operation Amazon MQ models.
///
/// Source: the operations bound to the service shape of
/// `services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json`.
const MQ_OPERATIONS: &[&str] = &[
    "CreateBroker",
    "CreateConfiguration",
    "CreateTags",
    "CreateUser",
    "DeleteBroker",
    "DeleteConfiguration",
    "DeleteTags",
    "DeleteUser",
    "DescribeBroker",
    "DescribeBrokerEngineTypes",
    "DescribeBrokerInstanceOptions",
    "DescribeConfiguration",
    "DescribeConfigurationRevision",
    "DescribeSharedResources",
    "DescribeUser",
    "ListBrokers",
    "ListConfigurationRevisions",
    "ListConfigurations",
    "ListTags",
    "ListUsers",
    "Promote",
    "RebootBroker",
    "UpdateBroker",
    "UpdateConfiguration",
    "UpdateUser",
];

/// The Amazon MQ operations whose only effect is their own answer: every broker,
/// configuration, revision, user, shared-resource and tag READ, and the two
/// catalogue reads of the engine types and instance options beside them. Each of
/// the rest creates, updates or deletes a broker, a configuration, a user or a
/// tag, or moves a broker (`Promote`, `RebootBroker`).
///
/// Source: each operation's own documentation in the model named above — the
/// reads "return information about", "return a list of" or "describe" what they
/// name and change none of it.
const MQ_READ_ONLY: &[&str] = &[
    "DescribeBroker",
    "DescribeBrokerEngineTypes",
    "DescribeBrokerInstanceOptions",
    "DescribeConfiguration",
    "DescribeConfigurationRevision",
    "DescribeSharedResources",
    "DescribeUser",
    "ListBrokers",
    "ListConfigurationRevisions",
    "ListConfigurations",
    "ListTags",
    "ListUsers",
];

/// The `@required` input members of the Amazon MQ operations this slice holds
/// them for, alphabetically within each operation and in the SDK request
/// document's spelling of each ([`ServiceApis::required_input`]) — this model
/// already names its own members that way, so each is stated verbatim.
///
/// Every required member is here whatever binding this model gives it: the
/// resource a tag write addresses and the broker, configuration and user a call
/// names travel in the URI path (`CreateTags$ResourceArn`,
/// `DescribeBroker$BrokerId`), the keys a tag removal names travel in the query
/// string (`DeleteTags$TagKeys`), and the rest form the body — all of them part
/// of the one request document a caller writes.
///
/// An operation with no entry here requires no input member at all: the two
/// catalogue reads and three of the listings (`DescribeBrokerEngineTypes`,
/// `DescribeBrokerInstanceOptions`, `ListBrokers`, `ListConfigurations`) take a
/// request whose every member is optional.
///
/// Source: each operation's input in the model named above.
const MQ_REQUIRED_INPUT: &[(&str, &[&str])] = &[
    (
        "CreateBroker",
        &[
            "BrokerName",
            "DeploymentMode",
            "EngineType",
            "HostInstanceType",
            "PubliclyAccessible",
        ],
    ),
    ("CreateConfiguration", &["EngineType", "Name"]),
    ("CreateTags", &["ResourceArn"]),
    ("CreateUser", &["BrokerId", "Password", "Username"]),
    ("DeleteBroker", &["BrokerId"]),
    ("DeleteConfiguration", &["ConfigurationId"]),
    ("DeleteTags", &["ResourceArn", "TagKeys"]),
    ("DeleteUser", &["BrokerId", "Username"]),
    ("DescribeBroker", &["BrokerId"]),
    ("DescribeConfiguration", &["ConfigurationId"]),
    (
        "DescribeConfigurationRevision",
        &["ConfigurationId", "ConfigurationRevision"],
    ),
    ("DescribeSharedResources", &["BrokerId"]),
    ("DescribeUser", &["BrokerId", "Username"]),
    ("ListConfigurationRevisions", &["ConfigurationId"]),
    ("ListTags", &["ResourceArn"]),
    ("ListUsers", &["BrokerId"]),
    ("Promote", &["BrokerId", "Mode"]),
    ("RebootBroker", &["BrokerId"]),
    ("UpdateBroker", &["BrokerId"]),
    ("UpdateConfiguration", &["ConfigurationId", "Data"]),
    ("UpdateUser", &["BrokerId", "Username"]),
];

#[cfg(test)]
mod tests {
    use super::{apis_of, synchronous_api, SERVICE_APIS};

    /// The request document a target states, from the members `written` names
    /// it by.
    fn document(written: &[(&str, &str)]) -> ::serde_json::Map<String, ::serde_json::Value> {
        written
            .iter()
            .map(|(member, value)| {
                (
                    (*member).to_string(),
                    ::serde_json::Value::String((*value).to_string()),
                )
            })
            .collect()
    }

    /// RULE: the members an operation's input requires are every `@required`
    /// member of that input, whatever binding the operation's own protocol gives
    /// one — the URI path, the query string or the body are all parts of the one
    /// request document a caller writes.
    ///
    /// The rows span the bindings a required member is given (a path label, a
    /// query parameter, a body member, and the two kinds beside each other),
    /// the services the table holds, an operation whose input requires nothing,
    /// and an operation the table states no list for.
    #[test]
    fn an_operations_required_members_span_every_binding_it_gives_them() {
        // (case, service, action, the members the input requires)
        // Source: each operation's input in the model each entry above names,
        // read through `smithy_query(query="shape")`.
        let rows: [(&str, &str, &str, Option<&[&str]>); 10] = [
            (
                "a tag write whose one required member is a path label",
                "mq",
                "createTags",
                Some(&["ResourceArn"]),
            ),
            (
                "a tag removal requiring a path label and a query parameter",
                "mq",
                "deleteTags",
                Some(&["ResourceArn", "TagKeys"]),
            ),
            (
                "a configuration update requiring a path label and a body member",
                "mq",
                "updateConfiguration",
                Some(&["ConfigurationId", "Data"]),
            ),
            (
                "a broker create, whose required members are all body members",
                "mq",
                "createBroker",
                Some(&[
                    "BrokerName",
                    "DeploymentMode",
                    "EngineType",
                    "HostInstanceType",
                    "PubliclyAccessible",
                ]),
            ),
            (
                "a user create requiring two path labels and a body member",
                "mq",
                "createUser",
                Some(&["BrokerId", "Password", "Username"]),
            ),
            (
                "an operation whose every input member is optional",
                "mq",
                "listBrokers",
                None,
            ),
            (
                "the same operation in the model's own case",
                "mq",
                "CreateTags",
                Some(&["ResourceArn"]),
            ),
            ("a queue send", "sqs", "sendMessage", Some(&["MessageBody", "QueueUrl"])),
            (
                "an operation of another REST service with a path-bound member",
                "securityagent",
                "tagResource",
                Some(&["ResourceArn", "Tags"]),
            ),
            (
                "an operation the table states no list for",
                "securityagent",
                "updateIntegration",
                None,
            ),
        ];
        for (case, service, action, expected) in rows {
            let read = apis_of(service).and_then(|apis| apis.required_input_of(action));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {service}:{action}, got {read:?}"
            );
        }
    }

    /// One row of the missing-member table: the service and the action, the members the
    /// request document is written with, and the members it is missing.
    type MissingRow = (
        &'static str,
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
        Option<&'static [&'static str]>,
    );

    /// RULE: a request document is missing a required member when it carries no
    /// member keyed EXACTLY as an SDK request document names it — a document that
    /// keys the member as the invoked model spells it states none of it — and the
    /// members reported are in the order the entry states them.
    ///
    /// The rows span how many members are owed, which binding the missing one
    /// has, the spelling the document writes a member in, a document carrying
    /// everything, an empty document, and an operation nothing is claimed about.
    #[test]
    fn a_missing_member_is_one_the_document_does_not_key_as_the_request_does() {
        // (case, service, action, the document's members, the members missing)
        let rows: [MissingRow; 10] = [
            (
                "a tag write carrying only the body member",
                "mq",
                "createTags",
                &[("Tags", "{}")],
                Some(&["ResourceArn"]),
            ),
            (
                "the same write carrying the path label beside it",
                "mq",
                "createTags",
                &[("ResourceArn", "arn:aws:mq:eu-west-2:000000000000:configuration:c-1"), ("Tags", "{}")],
                None,
            ),
            (
                "the same write keyed as the invoked model spells its members",
                "mq",
                "createTags",
                &[("resourceArn", "arn:aws:mq:eu-west-2:000000000000:configuration:c-1"), ("tags", "{}")],
                Some(&["ResourceArn"]),
            ),
            (
                "a tag removal carrying neither of the two it owes",
                "mq",
                "deleteTags",
                &[],
                Some(&["ResourceArn", "TagKeys"]),
            ),
            (
                "a tag removal carrying the query parameter alone",
                "mq",
                "deleteTags",
                &[("TagKeys", "owner")],
                Some(&["ResourceArn"]),
            ),
            (
                "a broker create carrying one of the five",
                "mq",
                "createBroker",
                &[("EngineType", "ACTIVEMQ")],
                Some(&[
                    "BrokerName",
                    "DeploymentMode",
                    "HostInstanceType",
                    "PubliclyAccessible",
                ]),
            ),
            (
                "a queue send carrying one of the two",
                "sqs",
                "sendMessage",
                &[("QueueUrl", "http://127.0.0.1/q")],
                Some(&["MessageBody"]),
            ),
            (
                "an agent-space update carrying its member in the model's own case",
                "securityagent",
                "updateAgentSpace",
                &[("agentSpaceId", "as-1")],
                Some(&["AgentSpaceId"]),
            ),
            (
                "the same update carrying it as the request document names it",
                "securityagent",
                "updateAgentSpace",
                &[("AgentSpaceId", "as-1")],
                None,
            ),
            (
                "an operation the table states no required members for",
                "securityagent",
                "updateIntegration",
                &[],
                None,
            ),
        ];
        for (case, service, action, written, expected) in rows {
            let read = apis_of(service)
                .and_then(|apis| apis.missing_input_of(action, &document(written)));
            let expected = expected.map(<[&str]>::to_vec);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {service}:{action} with {written:?}, \
                 got {read:?}"
            );
        }
    }

    /// RULE: an operation a service's model declares is one of its APIs,
    /// whatever case it is spelled in, and one it does not declare is not.
    ///
    /// The rows span the services the table holds, both spellings of an
    /// operation, an operation of ANOTHER service in the table, and a service
    /// the table holds nothing for.
    #[test]
    fn an_api_of_a_service_is_one_its_model_declares() {
        // (case, service, action, whether it is an API of that service)
        let rows: [(&str, &str, &str, bool); 12] = [
            ("a write, as a target ARN spells it", "dynamodb", "putItem", true),
            ("the same operation in the model's case", "dynamodb", "PutItem", true),
            ("a read of the same service", "dynamodb", "query", true),
            ("an operation no model declares", "dynamodb", "frobnicate", false),
            ("another service's operation", "dynamodb", "sendMessage", false),
            ("a queue write", "sqs", "sendMessage", true),
            ("a queue operation that does not exist", "sqs", "sendMessages", false),
            ("an agent-space update", "securityagent", "updateAgentSpace", true),
            ("the same operation in the model's case", "securityagent", "UpdateAgentSpace", true),
            ("an agent-space operation that does not exist", "securityagent", "renameAgentSpace", false),
            ("an operation of a REST service with a path-bound member", "securityagent", "tagResource", true),
            ("a service the table holds nothing for", "lambda", "invoke", false),
        ];
        for (case, service, action, expected) in rows {
            let read = apis_of(service).is_some_and(|apis| apis.names(action));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected} for {service}:{action}, got {read}"
            );
        }
    }

    /// RULE: an operation that only reads is one the table says so about, and
    /// the spelling decides nothing — a read whose name opens with a write verb
    /// and a write whose name opens with a read verb are both classed by the
    /// entry rather than by the prefix.
    #[test]
    fn an_operation_that_only_reads_is_the_one_the_entry_names() {
        // (case, service, action, whether it only reads)
        let rows: [(&str, &str, &str, bool); 16] = [
            ("an item read", "dynamodb", "getItem", true),
            ("a transactional read", "dynamodb", "transactGetItems", true),
            ("an item write", "dynamodb", "putItem", false),
            ("a PartiQL statement, which may write", "dynamodb", "executeStatement", false),
            ("a queue lookup", "sqs", "getQueueUrl", true),
            ("a receive, which starts a visibility timeout", "sqs", "receiveMessage", false),
            ("a purge, which deletes every message", "sqs", "purgeQueue", false),
            ("a send", "sqs", "sendMessage", false),
            ("an object read", "s3", "getObject", true),
            ("an object query, which changes nothing", "s3", "selectObjectContent", true),
            ("a restore, which starts one", "s3", "restoreObject", false),
            ("an object write", "s3", "putObject", false),
            ("a batch read of agent spaces", "securityagent", "batchGetAgentSpaces", true),
            ("a listing of them", "securityagent", "listAgentSpaces", true),
            (
                "an export, whose name reads like a read and which writes elsewhere",
                "securityagent",
                "batchExportFindings",
                false,
            ),
            ("an agent-space update", "securityagent", "updateAgentSpace", false),
        ];
        for (case, service, action, expected) in rows {
            let read = apis_of(service).is_some_and(|apis| apis.only_reads(action));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected} for {service}:{action}, got {read}"
            );
        }
    }

    /// RULE: an operation a service serves SYNCHRONOUSLY — the call performs the
    /// work and answers with its outcome — is one the table says so about, and
    /// neither the spelling nor the service decides it: the asynchronous twin of
    /// the same work, another operation of the same service and the same action
    /// named under another service are each no such operation. What comes back
    /// is the operation as the called model declares it, whichever spelling the
    /// target was written with.
    #[test]
    fn an_operation_served_synchronously_is_the_one_the_entry_names() {
        // (case, service, action, the operation the statement names, if any)
        let rows: [(&str, &str, &str, Option<&str>); 8] = [
            (
                "the synchronous start, as a target ARN spells it",
                "sfn",
                "startSyncExecution",
                Some("StartSyncExecution"),
            ),
            (
                "the same operation in the model's case",
                "sfn",
                "StartSyncExecution",
                Some("StartSyncExecution"),
            ),
            (
                "the service named in the case an ARN writes it in",
                "SFN",
                "startSyncExecution",
                Some("StartSyncExecution"),
            ),
            (
                "the asynchronous twin, which leaves the execution behind",
                "sfn",
                "startExecution",
                None,
            ),
            ("another operation of the same service", "sfn", "describeExecution", None),
            (
                "the same action named under another service",
                "sqs",
                "startSyncExecution",
                None,
            ),
            ("a send, which the queue keeps", "sqs", "sendMessage", None),
            ("a service the table holds nothing for", "lambda", "invoke", None),
        ];
        for (case, service, action, expected) in rows {
            let read = synchronous_api(service, action);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {service}:{action}, got {read:?}"
            );
        }
    }

    /// RULE: every entry holds a non-empty operation list, no service appears
    /// twice, and every operation it classes or states required members for is
    /// one of its own operations, those members in order.
    #[test]
    fn each_entry_is_consistent_with_its_own_operation_list() {
        for entry in SERVICE_APIS {
            assert!(
                !entry.operations.is_empty(),
                "case {:?}: a service in the table must hold an operation list",
                entry.service
            );
            let entries = SERVICE_APIS
                .iter()
                .filter(|other| other.service.eq_ignore_ascii_case(entry.service))
                .count();
            assert_eq!(
                entries, 1,
                "case {:?}: expected one entry for the service, got {entries}",
                entry.service
            );
            for operation in entry.read_only {
                assert!(
                    entry.names(operation),
                    "case {:?}: {operation} must be an operation of the service",
                    entry.service
                );
            }
            for (operation, required) in entry.required_input {
                assert!(
                    entry.names(operation),
                    "case {:?}: {operation} must be an operation of the service",
                    entry.service
                );
                assert!(
                    !required.is_empty(),
                    "case {:?}: {operation}'s entry must name the members it requires",
                    entry.service
                );
                let mut sorted = required.to_vec();
                sorted.sort_unstable();
                assert_eq!(
                    sorted, *required,
                    "case {:?}: {operation}'s required members must be in order",
                    entry.service
                );
                assert_eq!(
                    entry.required_input_of(operation),
                    Some(*required),
                    "case {:?}: {operation}'s required members must be found",
                    entry.service
                );
            }
        }
    }
}
