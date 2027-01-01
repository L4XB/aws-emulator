// SPDX-License-Identifier: CC0-1.0

//! Which Amazon-Web-Services-published CloudFormation RESOURCE types a resource provider
//! stands behind, and which ones none does.
//!
//! A resource type in the CloudFormation registry is provisioned by its resource provider:
//! the handler package whose `create`, `read`, `update` and `delete` handlers CloudFormation
//! calls to make, report and remove a resource of that type. The registry reports which of
//! those a type has as the type version's provisioning behaviour — `FULLY_MUTABLE` for a
//! provider that also updates the resource in place, `NON_PROVISIONABLE` for a type that
//! "doesn't include create, read, and delete handlers, and therefore can't actually be
//! provisioned" — and Cloud Control API, which acts on a resource ONLY through those
//! handlers, has nothing to call for a type in that last class.
//!
//! Two services need the same answer, so it lives here once: CloudFormation REPORTS the
//! class on every registry read of such a type, and Cloud Control API REFUSES an action
//! against a type in it. Held apart, a client could discover a non-provisionable type
//! through the registry and then have Cloud Control API accept a create against it.
//!
//! The class is the coarse reading of one thing the registry publishes per type: the
//! `handlers` block of its resource provider definition schema, which names the events that
//! provider answers one by one. That block is here too ([`DECLARED_HANDLERS`]), for the same
//! reason and for the same two readers: CloudFormation REPORTS it as part of the type's
//! schema, and Cloud Control API gates each of its actions on the one handler that action
//! would call — so a type the registry reports as having no list handler cannot be one whose
//! `ListResources` that API serves.

/// The Amazon-Web-Services-published RESOURCE types no resource provider stands behind.
///
/// Source: the resource types the CloudFormation User Guide documents as CloudFormation's
/// OWN, provisioned inside the stack that declares them rather than by a provider. A wait
/// condition and its handle are the stack's own synchronisation — the handle IS a pre-signed
/// URL the stack's signals are posted to, and the condition is the stack operation waiting
/// for them — and a custom resource's provisioning is the request CloudFormation sends to
/// the `ServiceToken` its declaration names, which is the author's own function or topic.
/// None of the three publishes a handler package, so none has a create, read or delete
/// handler anything outside a stack operation could call, which is the provisioning class
/// `NON_PROVISIONABLE` states.
///
/// The other kind in the class is a LEGACY type: one CloudFormation provisioned before the
/// resource-provider framework existed and still provisions with its own code inside the stack
/// that declares it, so its published schema declares no `handlers` block either and the
/// registry reports it in the same class. An IAM access key is one — the registry reports
/// `AWS::IAM::AccessKey` as `NON_PROVISIONABLE`, and with no source repository, because no
/// handler package is published for it — while a stack that declares one still gets its key,
/// created by CloudFormation itself through the owning service's own `CreateAccessKey`.
///
/// The subresource POLICY types that apply one document to a LIST of resources are legacy in
/// exactly that way: `AWS::SQS::QueuePolicy` names the queues it writes to in `Queues` and
/// `AWS::SNS::TopicPolicy` names its topics in `Topics`, while a resource provider's handlers
/// act on ONE resource at a time. That is why the provider-backed registry types for those same
/// documents are the single-resource `AWS::SQS::QueueInlinePolicy` (`Queue`) and
/// `AWS::SNS::TopicInlinePolicy` (`TopicArn`), and why the plural pair stays CloudFormation's
/// own: a stack that declares one still gets its document written, by CloudFormation itself
/// through the owning service's own `SetQueueAttributes`/`SetTopicAttributes`.
///
/// A LIST of names, because that is what this knowledge is: the registry holds a record for
/// each of them, and the class a record is reported in has to be the same one an action
/// against it is judged by.
pub const NON_PROVISIONABLE_RESOURCE_TYPES: &[&str] = &[
    "AWS::CloudFormation::CustomResource",
    "AWS::CloudFormation::WaitCondition",
    "AWS::CloudFormation::WaitConditionHandle",
    "AWS::IAM::AccessKey",
    "AWS::SNS::TopicPolicy",
    "AWS::SQS::QueuePolicy",
];

/// Whether the resource type `type_name` is one no resource provider stands behind
/// ([`NON_PROVISIONABLE_RESOURCE_TYPES`]) — so the registry reports it as
/// `NON_PROVISIONABLE` and an API that acts through a provider's handlers has none to call.
///
/// Every other type name, published or not, answers `false`: this module knows which types
/// have NO provider, not which ones exist.
pub fn is_non_provisionable(type_name: &str) -> bool {
    NON_PROVISIONABLE_RESOURCE_TYPES.contains(&type_name)
}

/// The names a resource provider definition schema declares its handlers under — the keys of
/// the schema's `handlers` object, one per event a provider answers.
pub mod handler {
    /// The handler that provisions one resource of the type.
    pub const CREATE: &str = "create";
    /// The handler that reports one resource of the type.
    pub const READ: &str = "read";
    /// The handler that changes one resource of the type in place.
    pub const UPDATE: &str = "update";
    /// The handler that removes one resource of the type.
    pub const DELETE: &str = "delete";
    /// The handler that enumerates the resources of the type an account and Region hold.
    pub const LIST: &str = "list";
}

/// The handlers a provider must declare for the type to be provisionable at all: without
/// all three the type "doesn't include create, read, and delete handlers, and therefore
/// can't actually be provisioned".
pub const PROVISIONING_HANDLERS: &[&str] = &[handler::CREATE, handler::READ, handler::DELETE];

/// Every handler a resource provider may declare, in the order a schema lists them.
pub const ALL_HANDLERS: &[&str] = &[
    handler::CREATE,
    handler::READ,
    handler::UPDATE,
    handler::DELETE,
    handler::LIST,
];

/// ONE event a resource provider answers, as the `handlers` block of its definition schema
/// declares it: the handler's name and the `permissions` that handler needs to run.
///
/// The two halves belong to one statement, so they are recorded as one: a handler a type
/// declares without the permissions it requires is a block a client cannot build a role from.
#[derive(Debug, Clone, Copy)]
pub struct DeclaredHandler {
    /// The event the provider answers, one of [`ALL_HANDLERS`].
    pub handler: &'static str,
    /// The permissions that handler requires, in the order the schema lists them.
    pub permissions: &'static [&'static str],
}

/// One row's statement that the type's provider answers `handler`, and what that handler needs
/// to run — written as a function so a row reads as the schema's own block does.
const fn answers(handler: &'static str, permissions: &'static [&'static str]) -> DeclaredHandler {
    DeclaredHandler {
        handler,
        permissions,
    }
}

/// The handlers the resource provider of each catalogued type declares, keyed by `TypeName`
/// — the keys of that type's published resource provider definition schema's `handlers`
/// object, in the order [`ALL_HANDLERS`] lists them, each with the `permissions` that handler
/// declares.
///
/// A handler's permissions are the IAM actions of the calls it MAKES: a handler acts on the
/// resource through the OWNING service's own API, so each call it makes needs the grant that
/// call needs, `<service prefix>:<operation name>`.
///
/// Catalog source: the `handlers` block of each type's resource provider definition schema,
/// as CloudFormation publishes it (`DescribeType`). The block is what states WHICH events
/// that provider answers, and therefore which actions an API acting through it can perform:
/// "the necessary permissions for each event handler are defined in the handlers section of
/// the resource type definition schema".
///
/// The catalogue is deliberately PARTIAL: a type with no row is one whose handler block this
/// emulator does not record, which states nothing — neither that an action is supported nor
/// that it is not — so every reader here falls open for it ([`declares_handler`]). A type
/// whose row is EMPTY is the other extreme and says something definite: its provider
/// declares no handler at all, which is the `NON_PROVISIONABLE` class
/// ([`NON_PROVISIONABLE_RESOURCE_TYPES`] names those, and the test below pins the two
/// statements together).
const DECLARED_HANDLERS: &[(&str, &[DeclaredHandler])] = &[
    // A certificate AWS Private CA issued: created, read and removed. A certificate is
    // re-issued rather than changed in place, and it is enumerated through the certificate
    // authority that issued it rather than on its own, so its provider declares neither an
    // update nor a list handler.
    (
        "AWS::ACMPCA::Certificate",
        &[
            answers(
                handler::CREATE,
                &["acm-pca:IssueCertificate", "acm-pca:GetCertificate"],
            ),
            answers(handler::READ, &["acm-pca:GetCertificate"]),
            answers(handler::DELETE, &["acm-pca:RevokeCertificate"]),
        ],
    ),
    // The certificate authority itself, which its provider answers for in full.
    (
        "AWS::ACMPCA::CertificateAuthority",
        &[
            answers(
                handler::CREATE,
                &[
                    "acm-pca:CreateCertificateAuthority",
                    "acm-pca:DescribeCertificateAuthority",
                    "acm-pca:TagCertificateAuthority",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "acm-pca:DescribeCertificateAuthority",
                    "acm-pca:GetCertificateAuthorityCsr",
                    "acm-pca:ListTags",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "acm-pca:UpdateCertificateAuthority",
                    "acm-pca:TagCertificateAuthority",
                    "acm-pca:UntagCertificateAuthority",
                ],
            ),
            answers(
                handler::DELETE,
                &[
                    "acm-pca:DeleteCertificateAuthority",
                    "acm-pca:DescribeCertificateAuthority",
                ],
            ),
            answers(handler::LIST, &["acm-pca:ListCertificateAuthorities"]),
        ],
    ),
    // The activation that installs a CA certificate on a certificate authority: created,
    // read, updated and removed, and not listed.
    (
        "AWS::ACMPCA::CertificateAuthorityActivation",
        &[
            answers(
                handler::CREATE,
                &[
                    "acm-pca:ImportCertificateAuthorityCertificate",
                    "acm-pca:UpdateCertificateAuthority",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "acm-pca:GetCertificateAuthorityCertificate",
                    "acm-pca:DescribeCertificateAuthority",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "acm-pca:ImportCertificateAuthorityCertificate",
                    "acm-pca:UpdateCertificateAuthority",
                ],
            ),
            answers(handler::DELETE, &["acm-pca:UpdateCertificateAuthority"]),
        ],
    ),
    // A resource-based permission on a certificate authority: granted, read and revoked,
    // never changed in place and not listed.
    (
        "AWS::ACMPCA::Permission",
        &[
            answers(handler::CREATE, &["acm-pca:CreatePermission"]),
            answers(handler::READ, &["acm-pca:ListPermissions"]),
            answers(handler::DELETE, &["acm-pca:DeletePermission"]),
        ],
    ),
    // A deployment of a configuration to an AppConfig environment: started, read, listed and
    // stopped. A deployment that has been started is not changed in place.
    (
        "AWS::AppConfig::Deployment",
        &[
            answers(
                handler::CREATE,
                &[
                    "appconfig:StartDeployment",
                    "appconfig:GetDeployment",
                    "appconfig:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &["appconfig:GetDeployment", "appconfig:ListTagsForResource"],
            ),
            answers(
                handler::DELETE,
                &["appconfig:StopDeployment", "appconfig:GetDeployment"],
            ),
            answers(handler::LIST, &["appconfig:ListDeployments"]),
        ],
    ),
    // The three AppConfig resources their provider answers for in full: an application, an
    // environment under it, and a configuration profile of that application.
    (
        "AWS::AppConfig::Application",
        &[
            answers(
                handler::CREATE,
                &["appconfig:CreateApplication", "appconfig:TagResource"],
            ),
            answers(
                handler::READ,
                &["appconfig:GetApplication", "appconfig:ListTagsForResource"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "appconfig:UpdateApplication",
                    "appconfig:TagResource",
                    "appconfig:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["appconfig:DeleteApplication"]),
            answers(handler::LIST, &["appconfig:ListApplications"]),
        ],
    ),
    (
        "AWS::AppConfig::ConfigurationProfile",
        &[
            answers(
                handler::CREATE,
                &[
                    "appconfig:CreateConfigurationProfile",
                    "appconfig:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "appconfig:GetConfigurationProfile",
                    "appconfig:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "appconfig:UpdateConfigurationProfile",
                    "appconfig:TagResource",
                    "appconfig:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["appconfig:DeleteConfigurationProfile"]),
            answers(handler::LIST, &["appconfig:ListConfigurationProfiles"]),
        ],
    ),
    (
        "AWS::AppConfig::Environment",
        &[
            answers(
                handler::CREATE,
                &["appconfig:CreateEnvironment", "appconfig:TagResource"],
            ),
            answers(
                handler::READ,
                &["appconfig:GetEnvironment", "appconfig:ListTagsForResource"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "appconfig:UpdateEnvironment",
                    "appconfig:TagResource",
                    "appconfig:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["appconfig:DeleteEnvironment"]),
            answers(handler::LIST, &["appconfig:ListEnvironments"]),
        ],
    ),
    // An API Gateway REST API, which its provider answers for in full. Amazon API Gateway's
    // own IAM actions are the HTTP METHODS of its control-plane API, so a handler's permissions
    // name the methods its calls use.
    (
        "AWS::ApiGateway::RestApi",
        &[
            answers(
                handler::CREATE,
                &[
                    "apigateway:POST",
                    "apigateway:PATCH",
                    "apigateway:PUT",
                    "apigateway:UpdateRestApiPolicy",
                ],
            ),
            answers(handler::READ, &["apigateway:GET"]),
            answers(
                handler::UPDATE,
                &[
                    "apigateway:GET",
                    "apigateway:PATCH",
                    "apigateway:PUT",
                    "apigateway:DELETE",
                    "apigateway:UpdateRestApiPolicy",
                ],
            ),
            answers(handler::DELETE, &["apigateway:DELETE"]),
            answers(handler::LIST, &["apigateway:GET"]),
        ],
    ),
    // A hosted configuration version: a new version is created rather than an existing one
    // changed, so the provider declares no update handler.
    (
        "AWS::AppConfig::HostedConfigurationVersion",
        &[
            answers(
                handler::CREATE,
                &["appconfig:CreateHostedConfigurationVersion"],
            ),
            answers(handler::READ, &["appconfig:GetHostedConfigurationVersion"]),
            answers(
                handler::DELETE,
                &["appconfig:DeleteHostedConfigurationVersion"],
            ),
            answers(
                handler::LIST,
                &["appconfig:ListHostedConfigurationVersions"],
            ),
        ],
    ),
    // An App Runner VPC connector: created, read, listed and removed. A connector's subnets
    // and security groups are settled when it is created, so there is no update handler.
    (
        "AWS::AppRunner::VpcConnector",
        &[
            answers(
                handler::CREATE,
                &[
                    "apprunner:CreateVpcConnector",
                    "apprunner:DescribeVpcConnector",
                    "apprunner:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "apprunner:DescribeVpcConnector",
                    "apprunner:ListTagsForResource",
                ],
            ),
            answers(handler::DELETE, &["apprunner:DeleteVpcConnector"]),
            answers(handler::LIST, &["apprunner:ListVpcConnectors"]),
        ],
    ),
    // An AppStream 2.0 app block: created, read and removed, with no update and no list
    // handler.
    (
        "AWS::AppStream::AppBlock",
        &[
            answers(
                handler::CREATE,
                &[
                    "appstream:CreateAppBlock",
                    "appstream:DescribeAppBlocks",
                    "appstream:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "appstream:DescribeAppBlocks",
                    "appstream:ListTagsForResource",
                ],
            ),
            answers(handler::DELETE, &["appstream:DeleteAppBlock"]),
        ],
    ),
    // An Amazon Bedrock guardrail, which its provider answers for in full.
    (
        "AWS::Bedrock::Guardrail",
        &[
            answers(
                handler::CREATE,
                &[
                    "bedrock:CreateGuardrail",
                    "bedrock:GetGuardrail",
                    "bedrock:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &["bedrock:GetGuardrail", "bedrock:ListTagsForResource"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "bedrock:UpdateGuardrail",
                    "bedrock:GetGuardrail",
                    "bedrock:TagResource",
                    "bedrock:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["bedrock:DeleteGuardrail"]),
            answers(handler::LIST, &["bedrock:ListGuardrails"]),
        ],
    ),
    // A published VERSION of a guardrail: cut, read and removed. A version is a snapshot, so
    // it is neither changed in place nor enumerated on its own.
    (
        "AWS::Bedrock::GuardrailVersion",
        &[
            answers(
                handler::CREATE,
                &["bedrock:CreateGuardrailVersion", "bedrock:GetGuardrail"],
            ),
            answers(handler::READ, &["bedrock:GetGuardrail"]),
            answers(handler::DELETE, &["bedrock:DeleteGuardrail"]),
        ],
    ),
    // An EC2 key pair: created (generated or imported), read, listed and removed. Its every
    // writable property is settled when the pair is made, so its provider declares no update
    // handler.
    (
        "AWS::EC2::KeyPair",
        &[
            answers(
                handler::CREATE,
                &[
                    "ec2:CreateKeyPair",
                    "ec2:ImportKeyPair",
                    "ec2:CreateTags",
                    "ec2:DescribeKeyPairs",
                ],
            ),
            answers(handler::READ, &["ec2:DescribeKeyPairs"]),
            answers(
                handler::DELETE,
                &["ec2:DeleteKeyPair", "ec2:DescribeKeyPairs"],
            ),
            answers(handler::LIST, &["ec2:DescribeKeyPairs"]),
        ],
    ),
    // The Amazon Kinesis Data Streams types. The data stream itself is created, read, changed in
    // place, enumerated and removed through that service's own API — `CreateStream`,
    // `DescribeStream`, the calls that change a live stream (`UpdateShardCount`,
    // `UpdateStreamMode`, `IncreaseStreamRetentionPeriod`, `AddTagsToStream` and the rest),
    // `DeleteStream` and `ListStreams` — and so is the delivery CHANNEL, whose own family is
    // `CreateChannel`/`DescribeChannel`/`UpdateChannel`/`DeleteChannel`/`ListChannels`.
    (
        "AWS::Kinesis::Stream",
        &[
            answers(
                handler::CREATE,
                &[
                    "kinesis:CreateStream",
                    "kinesis:DescribeStreamSummary",
                    "kinesis:IncreaseStreamRetentionPeriod",
                    "kinesis:AddTagsToStream",
                    "kinesis:ListTagsForStream",
                ],
            ),
            answers(
                handler::READ,
                &["kinesis:DescribeStreamSummary", "kinesis:ListTagsForStream"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "kinesis:UpdateShardCount",
                    "kinesis:UpdateStreamMode",
                    "kinesis:IncreaseStreamRetentionPeriod",
                    "kinesis:DecreaseStreamRetentionPeriod",
                    "kinesis:StartStreamEncryption",
                    "kinesis:StopStreamEncryption",
                    "kinesis:AddTagsToStream",
                    "kinesis:RemoveTagsFromStream",
                ],
            ),
            answers(
                handler::DELETE,
                &["kinesis:DeleteStream", "kinesis:DescribeStreamSummary"],
            ),
            answers(handler::LIST, &["kinesis:ListStreams"]),
        ],
    ),
    (
        "AWS::Kinesis::Channel",
        &[
            answers(
                handler::CREATE,
                &[
                    "kinesis:CreateChannel",
                    "kinesis:DescribeChannel",
                    "kinesis:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &["kinesis:DescribeChannel", "kinesis:ListTagsForResource"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "kinesis:UpdateChannel",
                    "kinesis:TagResource",
                    "kinesis:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["kinesis:DeleteChannel"]),
            answers(handler::LIST, &["kinesis:ListChannels"]),
        ],
    ),
    // The consumer registered with a data stream for enhanced fan-out: registered, read,
    // enumerated and deregistered through `RegisterStreamConsumer`, `DescribeStreamConsumer`,
    // `ListStreamConsumers` and `DeregisterStreamConsumer`. A registration IS the pair of a
    // consumer name and the stream it is registered with, and the owning service publishes
    // nothing that changes one in place, so its provider declares NO update handler.
    (
        "AWS::Kinesis::StreamConsumer",
        &[
            answers(
                handler::CREATE,
                &[
                    "kinesis:RegisterStreamConsumer",
                    "kinesis:DescribeStreamConsumer",
                ],
            ),
            answers(handler::READ, &["kinesis:DescribeStreamConsumer"]),
            answers(
                handler::DELETE,
                &[
                    "kinesis:DeregisterStreamConsumer",
                    "kinesis:DescribeStreamConsumer",
                ],
            ),
            answers(handler::LIST, &["kinesis:ListStreamConsumers"]),
        ],
    ),
    // The resource-based policy on a data stream or a registered consumer: written and
    // rewritten by `PutResourcePolicy`, read by `GetResourcePolicy` and removed by
    // `DeleteResourcePolicy`, so its provider answers create, read, update and delete — and the
    // owning service publishes nothing that enumerates such policies, so it declares no list
    // handler.
    (
        "AWS::Kinesis::ResourcePolicy",
        &[
            answers(
                handler::CREATE,
                &["kinesis:PutResourcePolicy", "kinesis:GetResourcePolicy"],
            ),
            answers(handler::READ, &["kinesis:GetResourcePolicy"]),
            answers(
                handler::UPDATE,
                &["kinesis:PutResourcePolicy", "kinesis:GetResourcePolicy"],
            ),
            answers(handler::DELETE, &["kinesis:DeleteResourcePolicy"]),
        ],
    ),
    // The AWS Lake Formation grant of Data Catalog permissions to a principal: granted, read,
    // enumerated and revoked. Every property of a grant is part of the grant itself — the owning
    // service publishes `GrantPermissions` and `RevokePermissions` and nothing that changes one
    // in place — so its provider declares NO update handler.
    (
        "AWS::LakeFormation::PrincipalPermissions",
        &[
            answers(
                handler::CREATE,
                &[
                    "lakeformation:GrantPermissions",
                    "lakeformation:ListPermissions",
                ],
            ),
            answers(handler::READ, &["lakeformation:ListPermissions"]),
            answers(
                handler::DELETE,
                &[
                    "lakeformation:RevokePermissions",
                    "lakeformation:ListPermissions",
                ],
            ),
            answers(handler::LIST, &["lakeformation:ListPermissions"]),
        ],
    ),
    // The association of Lake Formation tags with a Data Catalog resource: added, read,
    // enumerated and removed. An association IS the pair of a resource and the tags on it, so
    // there is nothing an update could change in place and its provider declares no update
    // handler either.
    (
        "AWS::LakeFormation::TagAssociation",
        &[
            answers(
                handler::CREATE,
                &[
                    "lakeformation:AddLFTagsToResource",
                    "lakeformation:GetResourceLFTags",
                ],
            ),
            answers(handler::READ, &["lakeformation:GetResourceLFTags"]),
            answers(
                handler::DELETE,
                &["lakeformation:RemoveLFTagsFromResource"],
            ),
            answers(handler::LIST, &["lakeformation:GetResourceLFTags"]),
        ],
    ),
    // One statement of a Lambda layer version's resource-based policy: added, read and
    // removed through that service's own `AddLayerVersionPermission`, `GetLayerVersionPolicy`
    // and `RemoveLayerVersionPermission`. Every property of a grant is part of the statement
    // itself and the owning service publishes nothing that changes one in place, so its
    // provider declares NO update handler; a grant is reached through the layer version it is
    // on rather than enumerated, so it declares no list handler either.
    (
        "AWS::Lambda::LayerVersionPermission",
        &[
            answers(
                handler::CREATE,
                &[
                    "lambda:AddLayerVersionPermission",
                    "lambda:GetLayerVersionPolicy",
                ],
            ),
            answers(handler::READ, &["lambda:GetLayerVersionPolicy"]),
            answers(handler::DELETE, &["lambda:RemoveLayerVersionPermission"]),
        ],
    ),
    // The AWS Elemental MediaTailor channel assembly resources and the playback configuration.
    // Each of them is created, read, changed in place, enumerated and removed through the
    // owning service's own API — `CreateChannel`/`DescribeChannel`/`UpdateChannel`/
    // `ListChannels`/`DeleteChannel` and the matching families for the source location, the
    // live and VOD sources under it, and the playback configuration.
    (
        "AWS::MediaTailor::Channel",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:CreateChannel",
                    "mediatailor:DescribeChannel",
                    "mediatailor:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "mediatailor:DescribeChannel",
                    "mediatailor:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:UpdateChannel",
                    "mediatailor:TagResource",
                    "mediatailor:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeleteChannel"]),
            answers(handler::LIST, &["mediatailor:ListChannels"]),
        ],
    ),
    // The one exception is a channel's access POLICY, which is the policy OF ONE CHANNEL and
    // is therefore reached through the channel rather than enumerated: the owning service
    // publishes `PutChannelPolicy`, `GetChannelPolicy` and `DeleteChannelPolicy` and no
    // listing operation at all, so its provider declares create, read, update and delete and
    // NO list handler.
    (
        "AWS::MediaTailor::ChannelPolicy",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:PutChannelPolicy",
                    "mediatailor:GetChannelPolicy",
                ],
            ),
            answers(handler::READ, &["mediatailor:GetChannelPolicy"]),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:PutChannelPolicy",
                    "mediatailor:GetChannelPolicy",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeleteChannelPolicy"]),
        ],
    ),
    (
        "AWS::MediaTailor::LiveSource",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:CreateLiveSource",
                    "mediatailor:DescribeLiveSource",
                    "mediatailor:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "mediatailor:DescribeLiveSource",
                    "mediatailor:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:UpdateLiveSource",
                    "mediatailor:TagResource",
                    "mediatailor:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeleteLiveSource"]),
            answers(handler::LIST, &["mediatailor:ListLiveSources"]),
        ],
    ),
    (
        "AWS::MediaTailor::PlaybackConfiguration",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:PutPlaybackConfiguration",
                    "mediatailor:GetPlaybackConfiguration",
                    "mediatailor:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "mediatailor:GetPlaybackConfiguration",
                    "mediatailor:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:PutPlaybackConfiguration",
                    "mediatailor:TagResource",
                    "mediatailor:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeletePlaybackConfiguration"]),
            answers(handler::LIST, &["mediatailor:ListPlaybackConfigurations"]),
        ],
    ),
    (
        "AWS::MediaTailor::SourceLocation",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:CreateSourceLocation",
                    "mediatailor:DescribeSourceLocation",
                    "mediatailor:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "mediatailor:DescribeSourceLocation",
                    "mediatailor:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:UpdateSourceLocation",
                    "mediatailor:TagResource",
                    "mediatailor:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeleteSourceLocation"]),
            answers(handler::LIST, &["mediatailor:ListSourceLocations"]),
        ],
    ),
    (
        "AWS::MediaTailor::VodSource",
        &[
            answers(
                handler::CREATE,
                &[
                    "mediatailor:CreateVodSource",
                    "mediatailor:DescribeVodSource",
                    "mediatailor:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "mediatailor:DescribeVodSource",
                    "mediatailor:ListTagsForResource",
                ],
            ),
            answers(
                handler::UPDATE,
                &[
                    "mediatailor:UpdateVodSource",
                    "mediatailor:TagResource",
                    "mediatailor:UntagResource",
                ],
            ),
            answers(handler::DELETE, &["mediatailor:DeleteVodSource"]),
            answers(handler::LIST, &["mediatailor:ListVodSources"]),
        ],
    ),
    // An EventBridge Scheduler schedule group: created, read, listed and removed. A group
    // carries nothing an update could change beside its tags.
    (
        "AWS::Scheduler::ScheduleGroup",
        &[
            answers(
                handler::CREATE,
                &[
                    "scheduler:CreateScheduleGroup",
                    "scheduler:GetScheduleGroup",
                    "scheduler:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &[
                    "scheduler:GetScheduleGroup",
                    "scheduler:ListTagsForResource",
                ],
            ),
            answers(
                handler::DELETE,
                &[
                    "scheduler:DeleteScheduleGroup",
                    "scheduler:GetScheduleGroup",
                ],
            ),
            answers(handler::LIST, &["scheduler:ListScheduleGroups"]),
        ],
    ),
    // An AWS IoT thing, which its provider answers for in full: that service publishes
    // `CreateThing`, `DescribeThing`, `UpdateThing` (which changes the attributes a thing
    // carries), `DeleteThing` and `ListThings`.
    (
        "AWS::IoT::Thing",
        &[
            answers(handler::CREATE, &["iot:CreateThing", "iot:DescribeThing"]),
            answers(handler::READ, &["iot:DescribeThing"]),
            answers(handler::UPDATE, &["iot:UpdateThing", "iot:DescribeThing"]),
            answers(handler::DELETE, &["iot:DeleteThing", "iot:DescribeThing"]),
            answers(handler::LIST, &["iot:ListThings"]),
        ],
    ),
    // An AWS IoT job template: created, read, listed and removed. Everything a template
    // deploys and the configuration it is deployed under are settled when that service makes
    // it — `CreateJobTemplate`, `DescribeJobTemplate`, `ListJobTemplates` and
    // `DeleteJobTemplate` are the whole family, with no call that changes one in place — so
    // its provider declares NO update handler.
    (
        "AWS::IoT::JobTemplate",
        &[
            answers(
                handler::CREATE,
                &[
                    "iot:CreateJobTemplate",
                    "iot:DescribeJobTemplate",
                    "iot:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &["iot:DescribeJobTemplate", "iot:ListTagsForResource"],
            ),
            answers(handler::DELETE, &["iot:DeleteJobTemplate"]),
            answers(handler::LIST, &["iot:ListJobTemplates"]),
        ],
    ),
    // A CloudWatch Logs LOG GROUP, which its provider answers for in full: that service
    // publishes `CreateLogGroup`, `DescribeLogGroups` (which both reads one and enumerates
    // them), `DeleteLogGroup`, and the calls that change a group in place — its retention
    // policy, its KMS key and its tags — which is the update handler.
    (
        "AWS::Logs::LogGroup",
        &[
            answers(
                handler::CREATE,
                &[
                    "logs:CreateLogGroup",
                    "logs:DescribeLogGroups",
                    "logs:PutRetentionPolicy",
                    "logs:TagResource",
                ],
            ),
            answers(
                handler::READ,
                &["logs:DescribeLogGroups", "logs:ListTagsForResource"],
            ),
            answers(
                handler::UPDATE,
                &[
                    "logs:DescribeLogGroups",
                    "logs:PutRetentionPolicy",
                    "logs:DeleteRetentionPolicy",
                    "logs:AssociateKmsKey",
                    "logs:DisassociateKmsKey",
                    "logs:TagResource",
                    "logs:UntagResource",
                ],
            ),
            answers(
                handler::DELETE,
                &["logs:DeleteLogGroup", "logs:DescribeLogGroups"],
            ),
            answers(handler::LIST, &["logs:DescribeLogGroups"]),
        ],
    ),
    // A LOG STREAM, which is one stream INSIDE a log group: created, read, enumerated and
    // removed through `CreateLogStream`, `DescribeLogStreams` (which both reads one and
    // enumerates the streams of a group) and `DeleteLogStream`. Everything a stream IS — the
    // group it belongs to and the name it answers to — is settled when it is made, and that
    // service publishes no call that changes one in place, so its provider declares NO update
    // handler.
    (
        "AWS::Logs::LogStream",
        &[
            answers(
                handler::CREATE,
                &["logs:CreateLogStream", "logs:DescribeLogStreams"],
            ),
            answers(handler::READ, &["logs:DescribeLogStreams"]),
            answers(
                handler::DELETE,
                &["logs:DeleteLogStream", "logs:DescribeLogStreams"],
            ),
            answers(handler::LIST, &["logs:DescribeLogStreams"]),
        ],
    ),
    // The other CloudWatch Logs resources of a log group's estate, each of which its provider
    // answers for in full: the metric filter and the subscription filter on a group's events,
    // the destination a subscription delivers to, the resource policy that lets another service
    // write to a group, and a saved Logs Insights query. Each is written, read, changed in
    // place, enumerated and removed through that service's own `Put*`/`Describe*`/`Delete*`
    // family — a `Put` both creates one and rewrites it, which is the update handler.
    (
        "AWS::Logs::MetricFilter",
        &[
            answers(
                handler::CREATE,
                &["logs:PutMetricFilter", "logs:DescribeMetricFilters"],
            ),
            answers(handler::READ, &["logs:DescribeMetricFilters"]),
            answers(
                handler::UPDATE,
                &["logs:PutMetricFilter", "logs:DescribeMetricFilters"],
            ),
            answers(
                handler::DELETE,
                &["logs:DeleteMetricFilter", "logs:DescribeMetricFilters"],
            ),
            answers(handler::LIST, &["logs:DescribeMetricFilters"]),
        ],
    ),
    (
        "AWS::Logs::SubscriptionFilter",
        &[
            answers(
                handler::CREATE,
                &[
                    "logs:PutSubscriptionFilter",
                    "logs:DescribeSubscriptionFilters",
                    "iam:PassRole",
                ],
            ),
            answers(handler::READ, &["logs:DescribeSubscriptionFilters"]),
            answers(
                handler::UPDATE,
                &[
                    "logs:PutSubscriptionFilter",
                    "logs:DescribeSubscriptionFilters",
                    "iam:PassRole",
                ],
            ),
            answers(
                handler::DELETE,
                &[
                    "logs:DeleteSubscriptionFilter",
                    "logs:DescribeSubscriptionFilters",
                ],
            ),
            answers(handler::LIST, &["logs:DescribeSubscriptionFilters"]),
        ],
    ),
    (
        "AWS::Logs::Destination",
        &[
            answers(
                handler::CREATE,
                &[
                    "logs:PutDestination",
                    "logs:PutDestinationPolicy",
                    "logs:DescribeDestinations",
                    "iam:PassRole",
                ],
            ),
            answers(handler::READ, &["logs:DescribeDestinations"]),
            answers(
                handler::UPDATE,
                &[
                    "logs:PutDestination",
                    "logs:PutDestinationPolicy",
                    "logs:DescribeDestinations",
                    "iam:PassRole",
                ],
            ),
            answers(
                handler::DELETE,
                &["logs:DeleteDestination", "logs:DescribeDestinations"],
            ),
            answers(handler::LIST, &["logs:DescribeDestinations"]),
        ],
    ),
    (
        "AWS::Logs::ResourcePolicy",
        &[
            answers(
                handler::CREATE,
                &["logs:PutResourcePolicy", "logs:DescribeResourcePolicies"],
            ),
            answers(handler::READ, &["logs:DescribeResourcePolicies"]),
            answers(
                handler::UPDATE,
                &["logs:PutResourcePolicy", "logs:DescribeResourcePolicies"],
            ),
            answers(
                handler::DELETE,
                &["logs:DeleteResourcePolicy", "logs:DescribeResourcePolicies"],
            ),
            answers(handler::LIST, &["logs:DescribeResourcePolicies"]),
        ],
    ),
    (
        "AWS::Logs::QueryDefinition",
        &[
            answers(
                handler::CREATE,
                &["logs:PutQueryDefinition", "logs:DescribeQueryDefinitions"],
            ),
            answers(handler::READ, &["logs:DescribeQueryDefinitions"]),
            answers(
                handler::UPDATE,
                &["logs:PutQueryDefinition", "logs:DescribeQueryDefinitions"],
            ),
            answers(
                handler::DELETE,
                &["logs:DeleteQueryDefinition", "logs:DescribeQueryDefinitions"],
            ),
            answers(handler::LIST, &["logs:DescribeQueryDefinitions"]),
        ],
    ),
    // One cell-level filter on a Data Catalog table: created, read, listed and removed through
    // AWS Lake Formation's own `CreateDataCellsFilter`, `GetDataCellsFilter`,
    // `ListDataCellsFilter` and `DeleteDataCellsFilter`. Its provider declares NO update
    // handler — every property of the type carries "Update requires: Replacement", so a filter
    // selecting different cells is a different filter.
    (
        "AWS::LakeFormation::DataCellsFilter",
        &[
            answers(
                handler::CREATE,
                &[
                    "lakeformation:CreateDataCellsFilter",
                    "lakeformation:ListDataCellsFilter",
                ],
            ),
            answers(handler::READ, &["lakeformation:ListDataCellsFilter"]),
            answers(handler::DELETE, &["lakeformation:DeleteDataCellsFilter"]),
            answers(handler::LIST, &["lakeformation:ListDataCellsFilter"]),
        ],
    ),
    // The three types CloudFormation serves ITSELF inside the stack that declares them: no
    // handler package at all, which is what [`NON_PROVISIONABLE_RESOURCE_TYPES`] states.
    ("AWS::CloudFormation::CustomResource", &[]),
    ("AWS::CloudFormation::WaitCondition", &[]),
    ("AWS::CloudFormation::WaitConditionHandle", &[]),
    // The LEGACY IAM access key, which CloudFormation provisions with its own code rather than
    // through a published handler package: its schema declares no `handlers` block, so the
    // registry reports it in that same class and an API acting through a handler has none to
    // call.
    ("AWS::IAM::AccessKey", &[]),
    // The two LEGACY subresource policies that apply one document to a LIST of resources, whose
    // provider-backed replacements are the single-resource `AWS::SQS::QueueInlinePolicy` and
    // `AWS::SNS::TopicInlinePolicy`: neither plural type publishes a handler package either, so
    // each is reported in the same class and an API acting through a handler has none to call.
    ("AWS::SQS::QueuePolicy", &[]),
    ("AWS::SNS::TopicPolicy", &[]),
];

/// The handler BLOCK `type_name`'s resource provider declares — each event it answers with the
/// permissions that handler requires — or `None` for a type whose handler block this emulator
/// does not record ([`DECLARED_HANDLERS`]).
///
/// What the registry REPORTS as the `handlers` member of the type's schema: one entry per
/// handler, each with its `permissions`.
#[must_use]
pub fn declared_handler_block(type_name: &str) -> Option<&'static [DeclaredHandler]> {
    DECLARED_HANDLERS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, handlers)| *handlers)
}

/// The handlers `type_name`'s resource provider declares, BY NAME, or `None` for a type whose
/// handler block this emulator does not record ([`DECLARED_HANDLERS`]).
///
/// The names of the one block [`declared_handler_block`] answers with, in the order it lists
/// them — read by every caller that asks WHICH events a provider answers rather than what one
/// of them requires, so neither can disagree with the other about a type.
#[must_use]
pub fn declared_handlers(type_name: &str) -> Option<&'static [&'static str]> {
    DECLARED_HANDLER_NAMES
        .get(type_name)
        .map(::std::vec::Vec::as_slice)
}

/// The names of every row of [`DECLARED_HANDLERS`], resolved ONCE per process: the catalogue is
/// a static of this crate, so the names of its rows are the same every time they are asked for,
/// and they are asked for on every action gate.
static DECLARED_HANDLER_NAMES: ::std::sync::LazyLock<
    ::std::collections::BTreeMap<&'static str, Vec<&'static str>>,
> = ::std::sync::LazyLock::new(|| {
    DECLARED_HANDLERS
        .iter()
        .map(|(type_name, handlers)| {
            (
                *type_name,
                handlers.iter().map(|declared| declared.handler).collect(),
            )
        })
        .collect()
});

/// The permissions `type_name`'s `handler` requires, or `None` where this emulator records no
/// such handler for the type — the list the registry publishes under that handler's own
/// `permissions`.
#[must_use]
pub fn handler_permissions(type_name: &str, handler: &str) -> Option<&'static [&'static str]> {
    declared_handler_block(type_name)?
        .iter()
        .find(|declared| declared.handler == handler)
        .map(|declared| declared.permissions)
}

/// Every resource type this catalogue records a handler block for.
///
/// A record ABOUT a type is a record OF that type: the registry that reports a type's
/// `handlers` holds a record for every type named here, so the two cannot disagree about which
/// types exist.
pub fn handler_catalogued_resource_types() -> impl Iterator<Item = &'static str> {
    DECLARED_HANDLERS.iter().map(|(type_name, _)| *type_name)
}

/// Whether `type_name`'s resource provider declares `handler` — asked by every API that acts
/// on a resource THROUGH that handler, before it dispatches.
///
/// FAIL-OPEN for a type the catalogue does not record: "this emulator does not know the
/// handler block" is not "the provider declares nothing", so such a type is served exactly as
/// it was. A type the catalogue DOES record is held to its row.
pub fn declares_handler(type_name: &str, handler: &str) -> bool {
    declared_handlers(type_name).is_none_or(|handlers| handlers.contains(&handler))
}

/// The properties a resource type's provider definition schema declares `required`: the ones
/// a model of that type cannot be without, in the order the schema lists them (which is the
/// alphabetical order the type's own reference publishes its properties in).
///
/// Catalog source: the `required` list of each type's published resource provider definition
/// schema, which the "AWS resource and property types reference" of the CloudFormation User
/// Guide publishes property by property as "Required: Yes".
///
/// Two readers, so it lives here once, exactly as the handler block and the identifiers above
/// are: the registry REPORTS this list as the `required` of the type's schema — a client reads
/// the registry to learn which properties a resource of the type cannot be created without —
/// and Cloud Control API REFUSES a model that omits one of them. Held apart, a client could
/// read one required list off the registry and have that API judge a model by another.
///
/// Deliberately PARTIAL, as the handler catalogue is: a type with no row states nothing — the
/// reader that needs an answer for it falls back on what it knows — while a row states the
/// whole `required` list of that type's schema, so a type whose schema requires nothing has no
/// row rather than an empty one.
const DECLARED_REQUIRED_PROPERTIES: &[(&str, &[&str])] = &[
    // `AWS::CloudFormation::Stack`: a stack IS the name it answers to for as long as it is
    // live — CloudFormation's own `CreateStack` declares `StackName` required and no name is
    // generated for a stack — so that name is the one property a model of the type cannot be
    // without.
    ("AWS::CloudFormation::Stack", &["StackName"]),
    // The two CloudFormation HOOK resource types: a resource of either ACTIVATES a Hook, and
    // what it takes to activate one is the type name the Hook answers to (`Alias`), the role
    // CloudFormation runs its handler under, what a refusal of a target does to the operation,
    // whether the Hook is invoked at all, which of a stack operation's targets it is invoked
    // against, and the HANDLER its verdict comes from — the Guard rule set at `RuleLocation`
    // for one, the function at `LambdaFunction` for the other. The reference publishes every
    // one of them with "Required: Yes", and none of them is something CloudFormation picks for
    // a Hook.
    (
        "AWS::CloudFormation::GuardHook",
        &[
            "Alias",
            "ExecutionRole",
            "FailureMode",
            "HookStatus",
            "RuleLocation",
            "TargetOperations",
        ],
    ),
    (
        "AWS::CloudFormation::LambdaHook",
        &[
            "Alias",
            "ExecutionRole",
            "FailureMode",
            "HookStatus",
            "LambdaFunction",
            "TargetOperations",
        ],
    ),
    // `AWS::CloudFormation::StackSet`: the reference publishes `PermissionModel` ("describes
    // how the IAM roles required for stack set operations are created") and `StackSetName`
    // with "Required: Yes" — a stack set is created under that name and operated through the
    // roles that model decides, and neither is something CloudFormation picks for it.
    (
        "AWS::CloudFormation::StackSet",
        &["PermissionModel", "StackSetName"],
    ),
    // `AWS::CloudWatch::Alarm`: "the arithmetic operation to use when comparing the specified
    // statistic and threshold" and "the number of periods over which data is compared to the
    // specified threshold" are the two the schema declares required.
    (
        "AWS::CloudWatch::Alarm",
        &["ComparisonOperator", "EvaluationPeriods"],
    ),
    // `AWS::IAM::AccessKey`: a key is minted FOR one IAM user — the owning service's own
    // `CreateAccessKey` is what mints it and the reference publishes `UserName` with "Required:
    // Yes" — so a model carrying no user describes no key.
    ("AWS::IAM::AccessKey", &["UserName"]),
    // `AWS::Kinesis::StreamConsumer`: a registration IS the pair of a consumer name and the
    // stream it reads — the owning service's `RegisterStreamConsumer` declares `ConsumerName`
    // and `StreamARN` required, and neither is something that service picks for a consumer —
    // so a model carrying either alone describes no registration.
    (
        "AWS::Kinesis::StreamConsumer",
        &["ConsumerName", "StreamARN"],
    ),
    // `AWS::IoT::JobTemplate`: a template IS the id it answers to and what its job document
    // does — AWS IoT's own `CreateJobTemplate` declares `jobTemplateId` and `description`
    // required, and neither is something that service picks for a template.
    ("AWS::IoT::JobTemplate", &["Description", "JobTemplateId"]),
    // `AWS::Lambda::LayerVersionPermission`: a grant IS the action it allows, on the layer
    // version it is on, to the principal it is made to — the reference publishes `Action`,
    // `LayerVersionArn` and `Principal` with "Required: Yes", and none of them is something the
    // owning service picks for a grant — so a model carrying any of them alone describes no
    // grant at all.
    (
        "AWS::Lambda::LayerVersionPermission",
        &["Action", "LayerVersionArn", "Principal"],
    ),
    // `AWS::Logs::LogStream`: a log stream is a stream INSIDE one log group, so the group it
    // belongs to is required; the stream's own name follows the generated-name rule.
    ("AWS::Logs::LogStream", &["LogGroupName"]),
    // `AWS::SSM::Parameter`: a parameter IS the value it holds, of the kind it is declared as,
    // and its name follows the generated-name rule.
    ("AWS::SSM::Parameter", &["Type", "Value"]),
    // `AWS::StepFunctions::StateMachine`: the role the state machine executes as is the one
    // member the schema declares required, the definition being declarable in either of its
    // forms.
    ("AWS::StepFunctions::StateMachine", &["RoleArn"]),
    // The two types that ARE the access policy of an Amazon SQS queue: each is the document and
    // the queue (or queues) it is installed on, and both schemas declare the document and the
    // queue property required — a model carrying neither describes no policy on any queue.
    ("AWS::SQS::QueuePolicy", &["PolicyDocument", "Queues"]),
    ("AWS::SQS::QueueInlinePolicy", &["PolicyDocument", "Queue"]),
    // `AWS::SecurityAgent::AgentSpace`: an agent space is addressed by the name it is created
    // under, so a model without one describes no agent space at all.
    ("AWS::SecurityAgent::AgentSpace", &["Name"]),
];

/// The properties `type_name`'s schema declares `required`
/// ([`DECLARED_REQUIRED_PROPERTIES`]), or `None` for a type whose `required` list this
/// emulator does not record.
pub fn declared_required_properties(type_name: &str) -> Option<&'static [&'static str]> {
    DECLARED_REQUIRED_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, required)| *required)
}

/// The keyword a resource provider schema states a CHOICE of subschemas under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionKeyword {
    /// `oneOf`: a model satisfies EXACTLY ONE of the subschemas.
    OneOf,
    /// `anyOf`: a model satisfies AT LEAST ONE of them.
    AnyOf,
}

impl CompositionKeyword {
    /// The member a schema states this composition under, which is the key the registry
    /// publishes it as.
    #[must_use]
    pub fn member(self) -> &'static str {
        match self {
            Self::OneOf => "oneOf",
            Self::AnyOf => "anyOf",
        }
    }
}

/// One composition a resource type's schema states at its ROOT, beside the keywords of its own
/// object: the keyword the choice is stated under and the subschemas it is between.
#[derive(Debug, Clone, Copy)]
pub struct DeclaredComposition {
    /// The keyword the schema states the choice under, which decides how many of the
    /// subschemas a model has to satisfy.
    pub keyword: CompositionKeyword,
    /// One entry per subschema, carrying the properties that subschema declares `required` —
    /// which is what a model taking that branch of the choice carries. A model satisfies a
    /// subschema when it names every one of them.
    pub subschemas: &'static [&'static [&'static str]],
}

/// The compositions each catalogued resource type's schema states at its ROOT: the choices a
/// model of the type has to make BESIDE the keywords of the schema's own object.
///
/// Catalog source: the `oneOf`/`anyOf` members of each type's published resource provider
/// definition schema, which state a choice between sets of properties rather than a constraint
/// on any one of them. `AWS::CloudFormation::StackSet` states one: a stack set is created from
/// a template given EITHER inline or by URL, which its schema spells as a `oneOf` between the
/// two subschemas requiring `TemplateBody` and `TemplateURL`.
///
/// Two readers, so it lives here once, exactly as the required list above does: the registry
/// REPORTS the member as part of the type's schema — a client reads it to learn which of two
/// properties a model of the type has to carry — and Cloud Control API JUDGES a model by it.
/// Held apart, a client could read one choice off the registry and have that API judge its
/// model by another.
///
/// Deliberately PARTIAL: a type with no row states no root composition, so a model of it is
/// judged by the schema's own keywords alone.
const DECLARED_ROOT_COMPOSITIONS: &[(&str, &[DeclaredComposition])] = &[(
    "AWS::CloudFormation::StackSet",
    &[DeclaredComposition {
        keyword: CompositionKeyword::OneOf,
        subschemas: &[&["TemplateBody"], &["TemplateURL"]],
    }],
)];

/// The compositions `type_name`'s schema states at its root
/// ([`DECLARED_ROOT_COMPOSITIONS`]) — the empty slice for a type that states none.
#[must_use]
pub fn declared_root_compositions(type_name: &str) -> &'static [DeclaredComposition] {
    DECLARED_ROOT_COMPOSITIONS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map_or(&[], |(_, compositions)| *compositions)
}

/// The object DEFINITIONS a resource provider schema publishes for the ITEMS of a property that
/// carries a list of them: the property, the definition its items are of, and the members that
/// definition declares `required`.
///
/// A schema states requirements at every level it defines, not only at the root, so a validator
/// holding a model to the type's schema needs the nested ones too — and they belong beside the
/// root `required` above, read from one record rather than restated per stage.
///
/// Catalog source: the `definitions` of each type's resource provider schema, as CloudFormation
/// publishes it (`DescribeType`). A definition is keyed by the PROPERTY rather than by the type
/// because the registry publishes one definition for every type that carries that property: the
/// `Tag` definition of a tag set is `required: ["Key", "Value"]` with both members `type:
/// string`, in every schema that declares a `Tags` list. A property absent from here states
/// nothing about its items, the position every catalogue here takes about what it does not
/// record.
const DECLARED_ITEM_DEFINITIONS: &[(&str, &str, &[&str])] = &[("Tags", "Tag", &["Key", "Value"])];

/// The definition the ITEMS of `property` are of and the members it declares `required`
/// ([`DECLARED_ITEM_DEFINITIONS`]), or `None` for a property whose items this emulator records
/// no definition for.
#[must_use]
pub fn declared_item_definition(property: &str) -> Option<(&'static str, &'static [&'static str])> {
    DECLARED_ITEM_DEFINITIONS
        .iter()
        .find(|(name, _, _)| *name == property)
        .map(|(_, definition, required)| (*definition, *required))
}

/// The IDENTIFIERS a resource type's schema declares, for the types whose handler block is
/// catalogued above: the `primaryIdentifier` pointers whose values together identify one
/// resource, and each `additionalIdentifiers` set a request may name one by instead.
///
/// Catalog source: the `primaryIdentifier` and `additionalIdentifiers` of each type's
/// published resource provider definition schema, with the `/properties/` prefix of each
/// pointer dropped.
///
/// Two readers, so it lives here once: the registry REPORTS these members as part of the
/// type's schema — a client reads them to learn which property to pass as the identifier of a
/// resource — and Cloud Control API RESOLVES a reference against them. Held apart, a client
/// could read one identifier off the registry and have that API refuse it.
///
/// A type absent from here states nothing: its identifier is whatever the reader that needs
/// one derives, which for Cloud Control API is the property the type's own name convention
/// gives it.
const DECLARED_IDENTIFIERS: &[(&str, DeclaredIdentifiers)] = &[
    (
        "AWS::ApiGateway::RestApi",
        DeclaredIdentifiers {
            primary: &["RestApiId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::Application",
        DeclaredIdentifiers {
            primary: &["ApplicationId"],
            // An application's NAME addresses it in AWS AppConfig — every
            // `ApplicationIdentifier` member of that service is "the application ID or name" —
            // so the schema publishes it as a second way to name one.
            additional: &[&["Name"]],
        },
    ),
    (
        "AWS::AppConfig::ConfigurationProfile",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "ConfigurationProfileId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::Deployment",
        DeclaredIdentifiers {
            // One rollout is addressed by the application, the environment it went into and
            // the number AppConfig allocated for it: `GetDeployment` and `StopDeployment` take
            // exactly those three, the first two as their URI labels and the number as the
            // last, and the service publishes no other way to name one.
            primary: &["ApplicationId", "EnvironmentId", "DeploymentNumber"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::Environment",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "EnvironmentId"],
            additional: &[],
        },
    ),
    (
        "AWS::AppConfig::HostedConfigurationVersion",
        DeclaredIdentifiers {
            primary: &["ApplicationId", "ConfigurationProfileId", "VersionNumber"],
            additional: &[],
        },
    ),
    (
        "AWS::CloudFormation::GuardHook",
        DeclaredIdentifiers {
            // A Hook is addressed by the registry ARN of the type name it was activated under:
            // its schema points `primaryIdentifier` at the read-only `/properties/HookArn`, so
            // no desired state carries it and CloudFormation assigns it from the alias.
            primary: &["HookArn"],
            additional: &[],
        },
    ),
    (
        "AWS::CloudFormation::LambdaHook",
        DeclaredIdentifiers {
            primary: &["HookArn"],
            additional: &[],
        },
    ),
    (
        "AWS::EC2::KeyPair",
        DeclaredIdentifiers {
            primary: &["KeyName"],
            // Amazon EC2 addresses a key pair by the id it assigned as well as by the name
            // the request supplied, so the schema publishes that id as a second way to name
            // one.
            additional: &[&["KeyPairId"]],
        },
    ),
    (
        "AWS::Lambda::LayerVersionPermission",
        DeclaredIdentifiers {
            // A grant is one statement OF one layer version's policy, and the type carries no
            // name of its own: its schema points `primaryIdentifier` at the read-only
            // `/properties/Id`, which names both halves — the layer version the statement is
            // on and the statement's own id.
            primary: &["Id"],
            additional: &[],
        },
    ),
    (
        "AWS::MediaTailor::ChannelPolicy",
        DeclaredIdentifiers {
            // A channel policy is the access policy OF ONE CHANNEL, so what identifies it is
            // that channel: its schema points `primaryIdentifier` at `/properties/ChannelName`,
            // and the type carries no name or id of its own — the owning service reaches one
            // only through the channel it belongs to.
            primary: &["ChannelName"],
            additional: &[],
        },
    ),
    (
        "AWS::Scheduler::ScheduleGroup",
        DeclaredIdentifiers {
            primary: &["Name"],
            additional: &[],
        },
    ),
];

/// The identifiers one catalogued resource type's schema declares.
#[derive(Debug, Clone, Copy)]
pub struct DeclaredIdentifiers {
    /// The `primaryIdentifier` pointers, in the order the schema lists them — which is the
    /// order their values are joined in where there is more than one.
    pub primary: &'static [&'static str],
    /// Each `additionalIdentifiers` set: one entry per SECONDARY identifier, each the
    /// properties that identifier is made of.
    pub additional: &'static [&'static [&'static str]],
}

/// The identifiers `type_name`'s schema declares ([`DECLARED_IDENTIFIERS`]), or `None` for a
/// type this catalogue states none for.
pub fn declared_identifiers(type_name: &str) -> Option<DeclaredIdentifiers> {
    DECLARED_IDENTIFIERS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, identifiers)| *identifiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalogued types are the only ones in the class, and the question is asked of
    /// the WHOLE name: a prefix of one, a suffix of one and a type of another service are
    /// each provisionable as far as this module is concerned.
    #[test]
    fn only_the_catalogued_types_have_no_provider() {
        let cases: &[(&str, bool)] = &[
            ("AWS::CloudFormation::WaitCondition", true),
            ("AWS::CloudFormation::WaitConditionHandle", true),
            ("AWS::CloudFormation::CustomResource", true),
            // A CloudFormation type of its own registry, which a provider does provision.
            ("AWS::CloudFormation::Stack", false),
            // Another service's type, from another namespace entirely.
            ("AWS::SQS::Queue", false),
            // The legacy subresource policies over a LIST of resources, beside the
            // single-resource replacements a provider DOES stand behind.
            ("AWS::SQS::QueuePolicy", true),
            ("AWS::SNS::TopicPolicy", true),
            ("AWS::SQS::QueueInlinePolicy", false),
            ("AWS::SNS::TopicInlinePolicy", false),
            // A name that merely CONTAINS a catalogued one, either way round.
            ("AWS::CloudFormation::WaitConditionHandleAlias", false),
            ("My::AWS::CloudFormation::WaitCondition", false),
            // A private extension of a third party, and a value that is no type name.
            ("My::Sample::Resource", false),
            ("", false),
        ];
        for (type_name, expected) in cases {
            let actual = is_non_provisionable(type_name);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}: expected is_non_provisionable {expected}, got {actual}"
            );
        }
    }

    /// The catalogue carries each name once and every entry is a three-segment type name,
    /// so neither a duplicate nor a malformed entry can reach a registry record.
    #[test]
    fn the_catalogue_is_a_set_of_type_names() {
        let mut seen: Vec<&str> = Vec::new();
        for type_name in NON_PROVISIONABLE_RESOURCE_TYPES {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the catalogue carries it twice"
            );
            seen.push(type_name);
            let segments: Vec<&str> = type_name.split("::").collect();
            assert!(
                segments.len() == 3 && segments.iter().all(|segment| !segment.is_empty()),
                "case {type_name:?}: expected three non-empty `::`-separated segments, got \
                 {segments:?}"
            );
        }
    }

    /// RULE: the handler catalogue names each type once, every row names only handlers a
    /// provider definition schema declares, each with the permissions that handler requires,
    /// and the two statements about a type with no provider agree — a type is
    /// `NON_PROVISIONABLE` exactly when its catalogued handler set is missing one of create,
    /// read and delete.
    #[test]
    fn the_handler_catalogue_and_the_provisioning_class_agree() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, block) in DECLARED_HANDLERS {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the handler catalogue carries it twice"
            );
            seen.push(type_name);
            let handlers: Vec<&str> = block.iter().map(|declared| declared.handler).collect();
            for declared in *block {
                assert!(
                    ALL_HANDLERS.contains(&declared.handler),
                    "case {type_name:?}: {:?} is not a handler a resource provider \
                     definition schema declares, expected one of {ALL_HANDLERS:?}",
                    declared.handler
                );
                assert_eq!(
                    handlers
                        .iter()
                        .filter(|handler| **handler == declared.handler)
                        .count(),
                    1,
                    "case {type_name:?}: the row declares {:?} twice",
                    declared.handler
                );
                // A handler is declared WITH what it needs to run: each permission is the IAM
                // action of a call the handler makes, `<service prefix>:<operation name>`.
                assert!(
                    !declared.permissions.is_empty(),
                    "case {type_name:?}: the {:?} handler must declare the permissions it \
                     requires",
                    declared.handler
                );
                for permission in declared.permissions {
                    let (prefix, action) = permission.split_once(':').unwrap_or_default();
                    assert!(
                        !prefix.is_empty()
                            && !action.is_empty()
                            && !action.contains(':')
                            && prefix.chars().all(|one| !one.is_uppercase()),
                        "case {type_name:?}/{:?}: expected the permission {permission:?} to be \
                         an IAM action of the form <service prefix>:<operation name>",
                        declared.handler
                    );
                }
            }
            let provisionable = PROVISIONING_HANDLERS
                .iter()
                .all(|required| handlers.contains(required));
            assert_eq!(
                provisionable,
                !is_non_provisionable(type_name),
                "case {type_name:?}: the handler set {handlers:?} and the provisioning class \
                 disagree"
            );
            assert_eq!(
                declared_handlers(type_name),
                Some(handlers.as_slice()),
                "case {type_name:?}: the names a reader asks for must be the row's own"
            );
        }
        for type_name in NON_PROVISIONABLE_RESOURCE_TYPES {
            assert_eq!(
                declared_handlers(type_name),
                Some(&[] as &[&str]),
                "case {type_name:?}: a type with no provider must be catalogued with no \
                 handler, got {:?}",
                declared_handlers(type_name)
            );
        }
    }

    /// RULE: a handler the catalogue records is recorded WITH the permissions it requires, and a
    /// handler (or a type) it does not record states none — so a reader asking what one handler
    /// needs gets the same answer the registry publishes under that handler.
    ///
    /// The rows differ along what is asked for: a handler of a type that declares every event,
    /// the one event an immutable type does NOT declare, a type whose provider declares no
    /// handler at all, a type the catalogue does not record, and a value that is no handler.
    #[test]
    fn a_recorded_handler_carries_the_permissions_it_requires() {
        let cases: &[(&str, &str, Option<&[&str]>)] = &[
            (
                "AWS::Logs::LogStream",
                handler::CREATE,
                Some(&["logs:CreateLogStream", "logs:DescribeLogStreams"]),
            ),
            (
                "AWS::Logs::LogStream",
                handler::LIST,
                Some(&["logs:DescribeLogStreams"]),
            ),
            ("AWS::Logs::LogStream", handler::UPDATE, None),
            (
                "AWS::IoT::Thing",
                handler::READ,
                Some(&["iot:DescribeThing"]),
            ),
            ("AWS::CloudFormation::WaitCondition", handler::READ, None),
            ("AWS::SQS::Queue", handler::CREATE, None),
            ("AWS::Logs::LogGroup", "describe", None),
        ];
        for (type_name, asked, expected) in cases {
            let actual = handler_permissions(type_name, asked);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}/{asked:?}: expected the permissions {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: the required-property catalogue names each type once, every row states at least
    /// one property (a type whose schema requires nothing has no row at all), and a type
    /// with no row states nothing.
    ///
    /// The rows differ along what the rule generalises over: one required property, several,
    /// and a type the catalogue does not record.
    #[test]
    fn the_required_property_catalogue_states_one_list_per_type() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, required) in DECLARED_REQUIRED_PROPERTIES {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the required-property catalogue carries it twice"
            );
            seen.push(type_name);
            assert!(
                !required.is_empty(),
                "case {type_name:?}: a row states the whole required list, so an empty one \
                 must be no row at all"
            );
            let mut sorted = required.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                sorted,
                *required,
                "case {type_name:?}: expected the properties in the order the type's \
                 reference publishes them, got {required:?}"
            );
        }
        let cases: &[(&str, Option<&[&str]>)] = &[
            ("AWS::Logs::LogStream", Some(&["LogGroupName"])),
            ("AWS::SSM::Parameter", Some(&["Type", "Value"])),
            (
                "AWS::CloudFormation::StackSet",
                Some(&["PermissionModel", "StackSetName"]),
            ),
            // Not recorded: the catalogue states nothing about it.
            ("AWS::SQS::Queue", None),
            ("My::Sample::Resource", None),
            ("", None),
        ];
        for (type_name, expected) in cases {
            let actual = declared_required_properties(type_name);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}: expected the required properties {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: the root-composition catalogue names each type once, every composition it states
    /// is a choice between at least two subschemas, each naming at least one property, and a
    /// type with no row states no composition at all.
    #[test]
    fn the_root_composition_catalogue_states_one_choice_set_per_type() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, compositions) in DECLARED_ROOT_COMPOSITIONS {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the root-composition catalogue carries it twice"
            );
            seen.push(type_name);
            assert!(
                !compositions.is_empty(),
                "case {type_name:?}: a row states the compositions the schema declares, so an \
                 empty one must be no row at all"
            );
            for composition in *compositions {
                assert!(
                    composition.subschemas.len() > 1,
                    "case {type_name:?}: a choice between {} subschemas is no choice, got {:?}",
                    composition.subschemas.len(),
                    composition.subschemas
                );
                for required in composition.subschemas {
                    assert!(
                        !required.is_empty(),
                        "case {type_name:?}: a subschema states the properties a model taking \
                         it carries, got none"
                    );
                }
            }
        }
        // The rows differ along whether the type states a composition at all: one that does,
        // one whose required list is recorded while no composition is, and a name the
        // catalogue does not record.
        let stack_set = declared_root_compositions("AWS::CloudFormation::StackSet");
        assert_eq!(
            stack_set.len(),
            1,
            "case \"a type whose schema states one choice\": expected one composition, got \
             {stack_set:?}"
        );
        assert_eq!(
            stack_set[0].keyword,
            CompositionKeyword::OneOf,
            "case \"a type whose schema states one choice\": expected it under {:?}, got {:?}",
            CompositionKeyword::OneOf.member(),
            stack_set[0].keyword.member()
        );
        for type_name in ["AWS::CloudFormation::Stack", "AWS::SQS::Queue", ""] {
            let stated = declared_root_compositions(type_name);
            assert!(
                stated.is_empty(),
                "case {type_name:?}: expected no root composition, got {stated:?}"
            );
        }
    }

    /// RULE: a catalogued type is held to its handler set, and a type the catalogue does not
    /// record falls open — every handler is taken to be declared for it, so nothing it serves
    /// today is refused because this catalogue is silent about it.
    #[test]
    fn only_a_catalogued_type_is_held_to_its_handler_set() {
        // The rows differ along which handler is asked for and whether the type declares it:
        // a type with no list handler, one with no update handler, one that declares every
        // handler, a type with no provider at all, a type the catalogue does not record, and
        // a value that is no type name.
        let cases: &[(&str, &str, bool)] = &[
            ("AWS::ACMPCA::Certificate", handler::LIST, false),
            ("AWS::ACMPCA::Certificate", handler::UPDATE, false),
            ("AWS::ACMPCA::Certificate", handler::READ, true),
            ("AWS::ACMPCA::CertificateAuthority", handler::LIST, true),
            ("AWS::ACMPCA::Permission", handler::LIST, false),
            ("AWS::ACMPCA::Permission", handler::UPDATE, false),
            ("AWS::ACMPCA::Permission", handler::READ, true),
            ("AWS::AppRunner::VpcConnector", handler::UPDATE, false),
            ("AWS::AppRunner::VpcConnector", handler::LIST, true),
            ("AWS::Bedrock::Guardrail", handler::LIST, true),
            ("AWS::Bedrock::GuardrailVersion", handler::LIST, false),
            ("AWS::LakeFormation::PrincipalPermissions", handler::UPDATE, false),
            ("AWS::LakeFormation::PrincipalPermissions", handler::LIST, true),
            ("AWS::LakeFormation::PrincipalPermissions", handler::CREATE, true),
            ("AWS::LakeFormation::TagAssociation", handler::UPDATE, false),
            ("AWS::LakeFormation::TagAssociation", handler::LIST, true),
            ("AWS::Scheduler::ScheduleGroup", handler::UPDATE, false),
            ("AWS::LakeFormation::DataCellsFilter", handler::UPDATE, false),
            ("AWS::LakeFormation::DataCellsFilter", handler::LIST, true),
            ("AWS::Logs::LogGroup", handler::UPDATE, true),
            // A log stream, whose provider declares every handler BUT update: a stream is
            // replaced rather than changed in place.
            ("AWS::Logs::LogStream", handler::UPDATE, false),
            ("AWS::Logs::LogStream", handler::LIST, true),
            ("AWS::CloudFormation::WaitCondition", handler::READ, false),
            // Not recorded: every handler falls open.
            ("AWS::SQS::Queue", handler::LIST, true),
            ("My::Sample::Resource", handler::CREATE, true),
            ("", handler::DELETE, true),
        ];
        for (type_name, asked, expected) in cases {
            let actual = declares_handler(type_name, asked);
            assert_eq!(
                actual, *expected,
                "case {type_name:?}/{asked:?}: expected declares_handler {expected}, got \
                 {actual}"
            );
        }
    }
}
