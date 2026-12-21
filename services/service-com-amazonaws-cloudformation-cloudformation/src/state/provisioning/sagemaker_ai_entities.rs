// SPDX-License-Identifier: CC0-1.0

//! The Amazon SageMaker AI entities a stack declares beside its Studio estate and its hosting
//! resources: an experiment and a trial component of one, the three lineage entities (an action,
//! an artifact and a context), an algorithm, a model package, a hub, a model card, an app image
//! configuration, a Studio lifecycle configuration, a Git code repository, a feature group and an
//! AI workload configuration — each created in that control plane itself.
//!
//! This is the per-type half of provisioning for fourteen resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in its
//! own module beside [`super::sagemaker_studio`] for the reason that module records — the
//! catalogue file is far past the length a change to this repository may touch — and is reached
//! through the same seam ([`super::Owner`]).
//!
//! ## Why these resources are really created
//!
//! Each of the fourteen is a first-class resource of that control plane, and the handle the stack
//! publishes for it is the one every later call takes: `DescribeExperiment` and `DeleteExperiment`
//! take an `ExperimentName`, `DescribeFeatureGroup` a `FeatureGroupName`, `DescribeArtifact` the
//! `ArtifactArn` that service minted, and a notebook instance's or a Studio app's configuration
//! names an app image or lifecycle configuration that service has to HOLD. A stack that reported
//! one of them created while nothing created it publishes — through `Ref`, through an output,
//! through another resource's property — an identifier that resolves to nothing, and the first
//! call a client makes with the deployed stack is refused for a reason the stack never reported.
//! Creating each resource in the service that owns it is what makes the identifier the stack
//! publishes one that service answers for, and what makes a declaration that control plane REFUSES
//! (a name it already holds, a status outside its own enum, an event-time feature absent from the
//! definitions) fail the resource and roll the stack back rather than be passed off as a stack
//! that completed.
//!
//! ## Whose the identity is
//!
//! Eleven of these types publish "Ref returns the Amazon Resource Name (ARN)" of the resource, so
//! the identity CloudFormation tracks one by is that ARN — computable before the create, since that
//! service builds it from the name the template decided and the one account id this emulator mints
//! — and the resource's own NAME, which is what every call of that service on it takes, travels
//! beside it in the attribute carrying it.
//!
//! The FEATURE GROUP is the one whose registry schema states the resource's own name as its primary
//! identifier, so its `Ref` returns that name and its ARN travels in the attribute beside it.
//!
//! The ARTIFACT and the MODEL PACKAGE are the two whose ARN that service MINTS something into
//! ([`crate::state::template::identity_is_service_assigned`] names each): `DescribeArtifact` and
//! `DeleteArtifact` take an `ArtifactArn` and nothing else — the artifact's own name is optional and
//! names an artifact in no call — and a model package registered IN a group carries the VERSION
//! that service allocated inside its ARN, which no template states. So each of those two adopts the
//! ARN its create answered as its physical resource id.
//!
//! What a resource PUBLISHES beyond that identity is what that service REPORTS about it: the
//! members its own read answers, read back once the resource exists ([`reported_attributes`]), so a
//! client's `Fn::GetAtt` over one of these resources reads the value that service holds.
//!
//! ## What the declarations are
//!
//! Every property these types publish is a member of the owning create under the SAME name, so the
//! resolved property document IS the request, with the one member CloudFormation decides — the
//! resource's name — set on the way out for every type but the two whose identity that service
//! mints. Source: each
//! create's own member list (`smithy_query(query="operation",operation="CreateExperiment,\
//! CreateTrialComponent,CreateAction,CreateArtifact,CreateContext,CreateAlgorithm,CreateHub,\
//! CreateModelCard,CreateAppImageConfig,CreateStudioLifecycleConfig,CreateCodeRepository,\
//! CreateModelPackage,CreateFeatureGroup,CreateAIWorkloadConfig")` on that service's model). The
//! catalogue below names those properties per type, and a declared property outside them is REFUSED
//! ([`refuse_unapplied_properties`]) rather than dropped: a resource reported created with less
//! than its declaration asked for is the shallow success these arms exist to avoid.
//!
//! Two readings stand between the declaration and the request, both because "all property values
//! in a template are strings" while the owning model types some members otherwise: a member that
//! model types as a number or a boolean is read as that type at every depth
//! ([`super::modelled_declaration`]), and a model card's `Content` — which that model types as the
//! TEXT of a document — carries the JSON text of a declaration that states it as a document
//! ([`super::policy_document_text`]).
//!
//! Each of these creates takes a `Tags` list, so every one of these resources carries the tags
//! CloudFormation gives it beside the declared ones, as the `[{Key, Value}]` list that service's
//! own `Tag` shape spells. A model package registered IN a group is the one exception — "If you
//! supply ModelPackageGroupName, your model package belongs to the model group you specify and uses
//! the tags associated with the model group. In this case, you cannot supply a tag argument" — so
//! nothing is tagged onto one of those, which is the request that service accepts.
//!
//! ## What the stack waits for, and what it deletes
//!
//! Four of them are answered in a status they serve nothing in: a FEATURE GROUP is `Creating` until
//! that service reports it `Created`, a HUB `Creating` until `InService`, and an ALGORITHM and a
//! MODEL PACKAGE `Pending`/`InProgress` while the validation their declaration asked for runs, until
//! `Completed`. Each of those resources' creation is held open until that service reports it ready
//! ([`readiness`]), and one it reports failed fails the resource with the reason that service gave.
//! The other ten exist the moment their own create answers.
//!
//! A delete is finished once SageMaker no longer holds the resource ([`removal`]), which is what
//! keeps a stack's teardown from reporting a resource gone while that service is still removing it.
//! Whether a resource is already gone is decided by READING it back and never by matching a
//! refusal's text: the reads and deletes of eleven of these types model a `ResourceNotFound`, while
//! an algorithm's, a code repository's and a model package's model none at all and answer that
//! service's `ValidationException` for an identifier it holds nothing under.
//!
//! ## What a declaration still cannot get
//!
//! `CreateStudioLifecycleConfig` is one of this emulator's SCAFFOLDED operations, so the arm below
//! asks that service for a Studio lifecycle configuration and is answered `NotImplemented`: the
//! resource FAILS with that answer and the stack rolls back, which is what a resource nothing
//! created must report. Cataloguing the type is still what a template needs — the alternative
//! refuses every template that declares one at submit, with the whole stack — and the create's own
//! stub issue is what makes a declaration of it deploy.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    call_json_rpc, key_value_tag_list, modelled_declaration, policy_document_text, storable_tags,
    Created, ModelledScalar, Readiness, Refusal, Removal, AWS_JSON_1_1,
};
use crate::state::provisioner::{SAGEMAKER_SIGNING_NAME, SAGEMAKER_TARGET_PREFIX};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state because
/// more than one module answers about them: the registry of recognised types carries each one, the
/// naming rules hold a generated name to the bound its own create's model states, and the two whose
/// identity that service assigns are named by the return-value rules.
pub(in crate::state) const SAGEMAKER_EXPERIMENT: &str = "AWS::SageMaker::Experiment";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_TRIAL_COMPONENT: &str = "AWS::SageMaker::TrialComponent";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_ACTION: &str = "AWS::SageMaker::Action";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_ARTIFACT: &str = "AWS::SageMaker::Artifact";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_CONTEXT: &str = "AWS::SageMaker::Context";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_ALGORITHM: &str = "AWS::SageMaker::Algorithm";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_HUB: &str = "AWS::SageMaker::Hub";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_MODEL_CARD: &str = "AWS::SageMaker::ModelCard";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_APP_IMAGE_CONFIG: &str = "AWS::SageMaker::AppImageConfig";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_STUDIO_LIFECYCLE_CONFIG: &str =
    "AWS::SageMaker::StudioLifecycleConfig";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_CODE_REPOSITORY: &str = "AWS::SageMaker::CodeRepository";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_MODEL_PACKAGE: &str = "AWS::SageMaker::ModelPackage";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_FEATURE_GROUP: &str = "AWS::SageMaker::FeatureGroup";
/// See [`SAGEMAKER_EXPERIMENT`].
pub(in crate::state) const SAGEMAKER_AI_WORKLOAD_CONFIG: &str =
    "AWS::SageMaker::AIWorkloadConfig";

/// The error code SageMaker answers for one of these resources it does not hold where its read and
/// its delete MODEL one: the `ResourceNotFound` of `DescribeExperiment`, `DescribeFeatureGroup` and
/// the rest (`smithy_query(query="operation",operation="DescribeExperiment,DescribeFeatureGroup")`).
const NOT_FOUND: &str = "ResourceNotFound";

/// The code that service answers for an identifier it holds nothing under where the read models no
/// not-found error at all — `DescribeAlgorithm`, `DescribeCodeRepository` and
/// `DescribeModelPackage` declare no errors, so that service validates the identifier and answers
/// the same `ValidationException` it answers for any other unusable input.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: a property
/// no call it makes carries. The same code the catalogue's own arms use.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a create that answered 2xx WITHOUT the identifier it minted is reported under: the
/// resource has no handle a client could call that service with, which is an internal failure of
/// that service rather than anything the declaration asked for.
const UNIDENTIFIED_FAILURE: &str = "InternalFailure";

/// The member a declared tag list reaches each create as.
const TAGS: &str = "Tags";

/// The member `CreateModelPackage` takes the model group a VERSION is registered in as, which is
/// what makes the registration a versioned one — and the member whose presence makes a `Tags`
/// argument one that call refuses.
const MODEL_PACKAGE_GROUP_NAME: &str = "ModelPackageGroupName";

/// The member a model card's content travels in, which that model types as the TEXT of a document.
const MODEL_CARD_CONTENT: &str = "Content";

/// The members of a resource's description this module reads where it waits for one: the status
/// that service reports it in, and the reason it gives for one it could not bring up.
const FAILURE_REASON: &str = "FailureReason";

/// The members of these descriptions the owning model types as TIMESTAMPS, which this service's
/// own JSON wire carries as the seconds since the epoch and CloudFormation publishes as an
/// ISO-8601 instant: the instants a resource was created and last changed, and the two a trial
/// component's own run is bounded by
/// (`smithy_query(query="operation",operation="DescribeExperiment,DescribeTrialComponent")` on that
/// service's model types each as `Timestamp`).
const TIMESTAMP_MEMBERS: &[&str] = &["CreationTime", "EndTime", "LastModifiedTime", "StartTime"];

/// How one of these resources reaches the state that service serves it in, for the four whose
/// create answers before it is there.
#[derive(Debug, PartialEq, Eq)]
struct StatusRule {
    /// The member the description reports the resource's status in.
    member: &'static str,
    /// The statuses that service SERVES the resource in.
    ready: &'static [&'static str],
    /// The statuses a resource on its way there is still in — the ones a wait brings it out of.
    coming_up: &'static [&'static str],
}

/// Which identifier CloudFormation TRACKS one of these resources by — the identity its `Ref`
/// returns and the handle the arms here make their calls about.
///
/// Visible to the rest of this service's state because the return-value rules compute that identity
/// before the resource exists ([`PublishedIdentity`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Identity {
    /// The resource's own NAME, which is the primary identifier that type's registry schema
    /// states: "Ref returns the name".
    Name,
    /// The ARN of the resource, which is "the Amazon Resource Name (ARN)" that type's `Ref`
    /// returns — computable before the create from the name the template decided, since that ARN
    /// is built from that name and the one account id this emulator mints.
    Arn,
    /// The ARN again, but one only the owning service can answer: an artifact's carries the opaque
    /// id that service assigned and a model package's the version it allocated, neither of which a
    /// template states.
    MintedArn,
}

/// One of the fourteen types: what it is called in that service's API, which calls reach it and
/// which properties its declaration carries.
#[derive(Debug, PartialEq, Eq)]
struct Entity {
    /// The `AWS::SageMaker::<Resource>` type a template declares.
    resource_type: &'static str,
    /// What the resource is CALLED in a sentence about it, for the reports a readiness answer
    /// words.
    noun: &'static str,
    /// The member the create takes the resource's name as.
    name_member: &'static str,
    /// The member the create ANSWERS the ARN that service minted in, which is also the
    /// `<Type>Arn` attribute the uniform convention publishes that ARN under.
    arn_member: &'static str,
    /// The member the read and the delete ADDRESS the resource by.
    address_member: &'static str,
    /// The resource segment the ARN carries before the resource's own name:
    /// `arn:aws:sagemaker:<region>:<account>:<segment><name>`, as the modelled ARN shape of that
    /// member spells it.
    arn_segment: &'static str,
    /// The two attributes the type publishes: the one carrying the ARN its `Ref` returns, and the
    /// one carrying the resource's own NAME, which is what every call of that service on it takes.
    published: &'static [&'static str],
    /// Which identifier CloudFormation tracks the resource by, which is what its `Ref` returns.
    identity: Identity,
    /// The operations this module asks for, by name — stated rather than spelled at each call so
    /// the target a refused resource reports and the request that was made cannot drift apart.
    create: &'static str,
    /// See [`Entity::create`].
    describe: &'static str,
    /// See [`Entity::create`].
    delete: &'static str,
    /// The code a read of a resource that service does not hold answers.
    absent_code: &'static str,
    /// Every property the type publishes, each a member of its create under the same name.
    properties: &'static [&'static str],
    /// The properties a description of one reports back, read in the type's own property
    /// vocabulary.
    reported: &'static [&'static str],
    /// How the resource reaches the state that service serves it in, or `None` for one that is
    /// there the moment its create answers.
    status: Option<StatusRule>,
}

/// Which of the fourteen types one resource is.
///
/// Visible to the whole of this service's state module, because it travels with [`super::Owner`]:
/// the algorithm resolves a type's owner once and passes it back here. It carries the type's own row
/// of [`ENTITIES`], so every arm below reads the one catalogue rather than a match of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) struct Kind(&'static Entity);

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    ENTITIES
        .iter()
        .find(|entity| entity.resource_type == resource_type)
        .map(Kind)
}

/// What one of these types publishes for a resource of it before that resource exists: the
/// attribute carrying its NAME, the attribute carrying its ARN, the resource segment that ARN is
/// built with, and whether that ARN is one only the owning service can mint.
///
/// Read by the return-value rules, which compute a resource's identity and its attributes from the
/// declaration ([`crate::state::template::return_values`]) and by the catalogue of the attributes
/// each type publishes: the identity a stack publishes and the one the arms here make their calls
/// about are read off the ONE table, so they cannot drift apart.
pub(in crate::state) struct PublishedIdentity {
    /// The attribute carrying the resource's own name.
    pub(in crate::state) name_attribute: &'static str,
    /// The attribute carrying the ARN that service minted, which is also the member its create
    /// answers that ARN in.
    pub(in crate::state) arn_attribute: &'static str,
    /// The resource segment that ARN carries before the resource's own name.
    pub(in crate::state) arn_segment: &'static str,
    /// Whether that ARN carries something no template states, so only the create can answer it.
    pub(in crate::state) identity: Identity,
}

/// What the type `resource_type` publishes ([`PublishedIdentity`]), or `None` for a type this
/// module does not own.
pub(in crate::state) fn published_identity(resource_type: &str) -> Option<PublishedIdentity> {
    kind_of(resource_type).map(|kind| PublishedIdentity {
        name_attribute: kind.0.name_member,
        arn_attribute: kind.0.arn_member,
        arn_segment: kind.0.arn_segment,
        identity: kind.0.identity,
    })
}

/// The attributes the type `resource_type` publishes beyond the identity its `Ref` returns, which
/// is the one carrying the resource's own name; empty for a type this module does not own.
pub(in crate::state) fn published_attributes_of(resource_type: &str) -> &'static [&'static str] {
    kind_of(resource_type).map_or(&[], |kind| kind.0.published)
}

/// Every type this module provisions, with the calls and the properties of each.
///
/// Each `properties` list is the owning create's own member list, which is what keeps a property the
/// type publishes from being dropped or refused as the API grows; each `reported` list is the subset
/// of those members the owning read answers under the same name, which is what a drift check
/// compares a declaration against.
const ENTITIES: &[Entity] = &[
    // An EXPERIMENT: the container the trial components of one body of work are grouped in,
    // addressed by its `ExperimentName` in every call of that service that reaches it.
    Entity {
        resource_type: SAGEMAKER_EXPERIMENT,
        noun: "experiment",
        name_member: "ExperimentName",
        arn_member: "ExperimentArn",
        address_member: "ExperimentName",
        arn_segment: "experiment/",
        published: &["ExperimentArn", "ExperimentName"],
        identity: Identity::Arn,
        create: "CreateExperiment",
        describe: "DescribeExperiment",
        delete: "DeleteExperiment",
        absent_code: NOT_FOUND,
        properties: &["Description", "DisplayName", "ExperimentName", TAGS],
        reported: &["Description", "DisplayName", "ExperimentName"],
        status: None,
    },
    // A TRIAL COMPONENT: one step of such a body of work, addressed by its own name.
    Entity {
        resource_type: SAGEMAKER_TRIAL_COMPONENT,
        noun: "trial component",
        name_member: "TrialComponentName",
        arn_member: "TrialComponentArn",
        address_member: "TrialComponentName",
        arn_segment: "experiment-trial-component/",
        published: &["TrialComponentArn", "TrialComponentName"],
        identity: Identity::Arn,
        create: "CreateTrialComponent",
        describe: "DescribeTrialComponent",
        delete: "DeleteTrialComponent",
        absent_code: NOT_FOUND,
        properties: &[
            "DisplayName",
            "EndTime",
            "InputArtifacts",
            "MetadataProperties",
            "OutputArtifacts",
            "Parameters",
            "StartTime",
            "Status",
            TAGS,
            "TrialComponentName",
        ],
        reported: &[
            "DisplayName",
            "EndTime",
            "InputArtifacts",
            "MetadataProperties",
            "OutputArtifacts",
            "Parameters",
            "StartTime",
            "Status",
            "TrialComponentName",
        ],
        status: None,
    },
    // An ACTION: the lineage entity recording something that was DONE, addressed by its own name.
    Entity {
        resource_type: SAGEMAKER_ACTION,
        noun: "action",
        name_member: "ActionName",
        arn_member: "ActionArn",
        address_member: "ActionName",
        arn_segment: "action/",
        published: &["ActionArn", "ActionName"],
        identity: Identity::Arn,
        create: "CreateAction",
        describe: "DescribeAction",
        delete: "DeleteAction",
        absent_code: NOT_FOUND,
        properties: &[
            "ActionName",
            "ActionType",
            "Description",
            "MetadataProperties",
            "Properties",
            "Source",
            "Status",
            TAGS,
        ],
        reported: &[
            "ActionName",
            "ActionType",
            "Description",
            "MetadataProperties",
            "Properties",
            "Source",
            "Status",
        ],
        status: None,
    },
    // An ARTIFACT: the lineage entity recording a THING that was produced or consumed. It is the
    // one of the three lineage entities that service mints an identifier for — `CreateArtifact`
    // takes no identifier for the artifact and `DescribeArtifact`/`DeleteArtifact` take the
    // `ArtifactArn` it answered — so the ARN is this resource's identity.
    Entity {
        resource_type: SAGEMAKER_ARTIFACT,
        noun: "artifact",
        name_member: "ArtifactName",
        arn_member: "ArtifactArn",
        address_member: "ArtifactArn",
        arn_segment: "artifact/",
        published: &["ArtifactArn", "ArtifactName"],
        identity: Identity::MintedArn,
        create: "CreateArtifact",
        describe: "DescribeArtifact",
        delete: "DeleteArtifact",
        absent_code: NOT_FOUND,
        properties: &[
            "ArtifactName",
            "ArtifactType",
            "MetadataProperties",
            "Properties",
            "Source",
            TAGS,
        ],
        reported: &[
            "ArtifactName",
            "ArtifactType",
            "MetadataProperties",
            "Properties",
            "Source",
        ],
        status: None,
    },
    // A CONTEXT: the lineage entity recording WHERE the work happened, addressed by its own name.
    Entity {
        resource_type: SAGEMAKER_CONTEXT,
        noun: "context",
        name_member: "ContextName",
        arn_member: "ContextArn",
        address_member: "ContextName",
        arn_segment: "context/",
        published: &["ContextArn", "ContextName"],
        identity: Identity::Arn,
        create: "CreateContext",
        describe: "DescribeContext",
        delete: "DeleteContext",
        absent_code: NOT_FOUND,
        properties: &[
            "ContextName",
            "ContextType",
            "Description",
            "Properties",
            "Source",
            TAGS,
        ],
        reported: &[
            "ContextName",
            "ContextType",
            "Description",
            "Properties",
            "Source",
        ],
        status: None,
    },
    // An ALGORITHM: the training image and specification a training job may be created from.
    // `CreateAlgorithm` answers it `Pending` — that service runs the validation the declaration
    // asked for before the algorithm can be used — so the resource waits for `Completed`.
    Entity {
        resource_type: SAGEMAKER_ALGORITHM,
        noun: "algorithm",
        name_member: "AlgorithmName",
        arn_member: "AlgorithmArn",
        address_member: "AlgorithmName",
        arn_segment: "algorithm/",
        published: &["AlgorithmArn", "AlgorithmName"],
        identity: Identity::Arn,
        create: "CreateAlgorithm",
        describe: "DescribeAlgorithm",
        delete: "DeleteAlgorithm",
        absent_code: VALIDATION_EXCEPTION,
        properties: &[
            "AlgorithmDescription",
            "AlgorithmName",
            "CertifyForMarketplace",
            "InferenceSpecification",
            TAGS,
            "TrainingSpecification",
            "ValidationSpecification",
        ],
        reported: &[
            "AlgorithmDescription",
            "AlgorithmName",
            "CertifyForMarketplace",
            "InferenceSpecification",
            "TrainingSpecification",
            "ValidationSpecification",
        ],
        status: Some(StatusRule {
            member: "AlgorithmStatus",
            ready: &["Completed"],
            coming_up: &["Pending", "InProgress"],
        }),
    },
    // A HUB: the curated collection of models and notebooks a Studio domain browses.
    // `CreateHub` answers it `Creating`, in which that service serves no content from it.
    Entity {
        resource_type: SAGEMAKER_HUB,
        noun: "hub",
        name_member: "HubName",
        arn_member: "HubArn",
        address_member: "HubName",
        arn_segment: "hub/",
        published: &["HubArn", "HubName"],
        identity: Identity::Arn,
        create: "CreateHub",
        describe: "DescribeHub",
        delete: "DeleteHub",
        absent_code: NOT_FOUND,
        properties: &[
            "HubDescription",
            "HubDisplayName",
            "HubName",
            "HubSearchKeywords",
            "S3StorageConfig",
            TAGS,
        ],
        reported: &[
            "HubDescription",
            "HubDisplayName",
            "HubName",
            "HubSearchKeywords",
            "S3StorageConfig",
        ],
        status: Some(StatusRule {
            member: "HubStatus",
            ready: &["InService"],
            coming_up: &["Creating", "Updating"],
        }),
    },
    // A MODEL CARD: the documented record of a model's intended use and risk rating.
    Entity {
        resource_type: SAGEMAKER_MODEL_CARD,
        noun: "model card",
        name_member: "ModelCardName",
        arn_member: "ModelCardArn",
        address_member: "ModelCardName",
        arn_segment: "model-card/",
        published: &["ModelCardArn", "ModelCardName"],
        identity: Identity::Arn,
        create: "CreateModelCard",
        describe: "DescribeModelCard",
        delete: "DeleteModelCard",
        absent_code: NOT_FOUND,
        properties: &[
            MODEL_CARD_CONTENT,
            "ModelCardName",
            "ModelCardStatus",
            "SecurityConfig",
            TAGS,
        ],
        reported: &[
            MODEL_CARD_CONTENT,
            "ModelCardName",
            "ModelCardStatus",
            "SecurityConfig",
        ],
        status: None,
    },
    // An APP IMAGE CONFIG: how a custom image is run as a Studio app, which a domain's settings
    // name by its own name.
    Entity {
        resource_type: SAGEMAKER_APP_IMAGE_CONFIG,
        noun: "app image configuration",
        name_member: "AppImageConfigName",
        arn_member: "AppImageConfigArn",
        address_member: "AppImageConfigName",
        arn_segment: "app-image-config/",
        published: &["AppImageConfigArn", "AppImageConfigName"],
        identity: Identity::Arn,
        create: "CreateAppImageConfig",
        describe: "DescribeAppImageConfig",
        delete: "DeleteAppImageConfig",
        absent_code: NOT_FOUND,
        properties: &[
            "AppImageConfigName",
            "CodeEditorAppImageConfig",
            "JupyterLabAppImageConfig",
            "KernelGatewayImageConfig",
            TAGS,
        ],
        reported: &[
            "AppImageConfigName",
            "CodeEditorAppImageConfig",
            "JupyterLabAppImageConfig",
            "KernelGatewayImageConfig",
        ],
        status: None,
    },
    // A STUDIO LIFECYCLE CONFIG: the script a Studio app runs at start-up, which a user profile's
    // or a space's settings name by its own name.
    Entity {
        resource_type: SAGEMAKER_STUDIO_LIFECYCLE_CONFIG,
        noun: "Studio lifecycle configuration",
        name_member: "StudioLifecycleConfigName",
        arn_member: "StudioLifecycleConfigArn",
        address_member: "StudioLifecycleConfigName",
        arn_segment: "studio-lifecycle-config/",
        published: &["StudioLifecycleConfigArn", "StudioLifecycleConfigName"],
        identity: Identity::Arn,
        create: "CreateStudioLifecycleConfig",
        describe: "DescribeStudioLifecycleConfig",
        delete: "DeleteStudioLifecycleConfig",
        absent_code: NOT_FOUND,
        properties: &[
            "StudioLifecycleConfigAppType",
            "StudioLifecycleConfigContent",
            "StudioLifecycleConfigName",
            TAGS,
        ],
        reported: &[
            "StudioLifecycleConfigAppType",
            "StudioLifecycleConfigContent",
            "StudioLifecycleConfigName",
        ],
        status: None,
    },
    // A CODE REPOSITORY: the Git repository a notebook instance or a Studio app clones, which a
    // notebook instance's `DefaultCodeRepository` names by its own name.
    Entity {
        resource_type: SAGEMAKER_CODE_REPOSITORY,
        noun: "code repository",
        name_member: "CodeRepositoryName",
        arn_member: "CodeRepositoryArn",
        address_member: "CodeRepositoryName",
        arn_segment: "code-repository/",
        published: &["CodeRepositoryArn", "CodeRepositoryName"],
        identity: Identity::Arn,
        create: "CreateCodeRepository",
        describe: "DescribeCodeRepository",
        delete: "DeleteCodeRepository",
        absent_code: VALIDATION_EXCEPTION,
        properties: &["CodeRepositoryName", "GitConfig", TAGS],
        reported: &["CodeRepositoryName", "GitConfig"],
        status: None,
    },
    // A MODEL PACKAGE: the registered, deployable model. One registered IN a group carries the
    // VERSION that service allocated inside its ARN, which no template states, so the ARN the
    // create answered is this resource's identity. `CreateModelPackage` answers it `Pending` while
    // the validation the declaration asked for runs.
    Entity {
        resource_type: SAGEMAKER_MODEL_PACKAGE,
        noun: "model package",
        name_member: "ModelPackageName",
        arn_member: "ModelPackageArn",
        address_member: "ModelPackageName",
        arn_segment: "model-package/",
        published: &["ModelPackageArn", "ModelPackageName"],
        identity: Identity::MintedArn,
        create: "CreateModelPackage",
        describe: "DescribeModelPackage",
        delete: "DeleteModelPackage",
        absent_code: VALIDATION_EXCEPTION,
        properties: &[
            "AdditionalInferenceSpecifications",
            "CertifyForMarketplace",
            "ClientToken",
            "CustomerMetadataProperties",
            "Domain",
            "DriftCheckBaselines",
            "InferenceSpecification",
            "ManagedStorageType",
            "MetadataProperties",
            "ModelApprovalStatus",
            "ModelCard",
            "ModelLifeCycle",
            "ModelMetrics",
            "ModelPackageDescription",
            MODEL_PACKAGE_GROUP_NAME,
            "ModelPackageName",
            "ModelPackageRegistrationType",
            "SamplePayloadUrl",
            "SecurityConfig",
            "SkipModelValidation",
            "SourceAlgorithmSpecification",
            "SourceUri",
            TAGS,
            "Task",
            "ValidationSpecification",
        ],
        reported: &[
            "AdditionalInferenceSpecifications",
            "CertifyForMarketplace",
            "CustomerMetadataProperties",
            "Domain",
            "DriftCheckBaselines",
            "InferenceSpecification",
            "ManagedStorageType",
            "MetadataProperties",
            "ModelApprovalStatus",
            "ModelLifeCycle",
            "ModelMetrics",
            "ModelPackageDescription",
            MODEL_PACKAGE_GROUP_NAME,
            "ModelPackageName",
            "ModelPackageRegistrationType",
            "SkipModelValidation",
            "SourceAlgorithmSpecification",
            "SourceUri",
            "Task",
            "ValidationSpecification",
        ],
        status: Some(StatusRule {
            member: "ModelPackageStatus",
            ready: &["Completed"],
            coming_up: &["Pending", "InProgress"],
        }),
    },
    // A FEATURE GROUP: the online and offline store a model's features are read from, whose own
    // NAME is the primary identifier its registry schema states — so its `Ref` returns that name —
    // and which every call of that service on it takes. `CreateFeatureGroup` answers it `Creating`
    // — that service provisions the stores after the call answers, and no record can be put or read
    // until it reports `Created`.
    Entity {
        resource_type: SAGEMAKER_FEATURE_GROUP,
        noun: "feature group",
        name_member: "FeatureGroupName",
        arn_member: "FeatureGroupArn",
        address_member: "FeatureGroupName",
        arn_segment: "feature-group/",
        published: &["FeatureGroupArn", "FeatureGroupName"],
        identity: Identity::Name,
        create: "CreateFeatureGroup",
        describe: "DescribeFeatureGroup",
        delete: "DeleteFeatureGroup",
        absent_code: NOT_FOUND,
        properties: &[
            "Description",
            "EventTimeFeatureName",
            "FeatureDefinitions",
            "FeatureGroupName",
            "OfflineStoreConfig",
            "OnlineStoreConfig",
            "RecordIdentifierFeatureName",
            "RoleArn",
            TAGS,
            "ThroughputConfig",
        ],
        reported: &[
            "Description",
            "EventTimeFeatureName",
            "FeatureDefinitions",
            "FeatureGroupName",
            "OfflineStoreConfig",
            "OnlineStoreConfig",
            "RecordIdentifierFeatureName",
            "RoleArn",
        ],
        status: Some(StatusRule {
            member: "FeatureGroupStatus",
            ready: &["Created"],
            coming_up: &["Creating"],
        }),
    },
    // An AI WORKLOAD CONFIG: the dataset and the per-workload settings an AI workload runs under,
    // addressed by its own name.
    Entity {
        resource_type: SAGEMAKER_AI_WORKLOAD_CONFIG,
        noun: "AI workload configuration",
        name_member: "AIWorkloadConfigName",
        arn_member: "AIWorkloadConfigArn",
        address_member: "AIWorkloadConfigName",
        arn_segment: "ai-workload-config/",
        published: &["AIWorkloadConfigArn", "AIWorkloadConfigName"],
        identity: Identity::Arn,
        create: "CreateAIWorkloadConfig",
        describe: "DescribeAIWorkloadConfig",
        delete: "DeleteAIWorkloadConfig",
        absent_code: NOT_FOUND,
        properties: &[
            "AIWorkloadConfigName",
            "AIWorkloadConfigs",
            "DatasetConfig",
            TAGS,
        ],
        reported: &["AIWorkloadConfigName", "AIWorkloadConfigs", "DatasetConfig"],
        status: None,
    },
];

/// Every `AWS::SageMaker::*` type this module registers, in one list: the catalogue of recognised
/// types and this module's own catalogue are checked against each other, so a type registered here
/// is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_ENTITY_TYPE: &[&str] = &[
    SAGEMAKER_ACTION,
    SAGEMAKER_AI_WORKLOAD_CONFIG,
    SAGEMAKER_ALGORITHM,
    SAGEMAKER_APP_IMAGE_CONFIG,
    SAGEMAKER_ARTIFACT,
    SAGEMAKER_CODE_REPOSITORY,
    SAGEMAKER_CONTEXT,
    SAGEMAKER_EXPERIMENT,
    SAGEMAKER_FEATURE_GROUP,
    SAGEMAKER_HUB,
    SAGEMAKER_MODEL_CARD,
    SAGEMAKER_MODEL_PACKAGE,
    SAGEMAKER_STUDIO_LIFECYCLE_CONFIG,
    SAGEMAKER_TRIAL_COMPONENT,
];

/// Create the resource one of these declarations asks for, in Amazon SageMaker AI itself — so a
/// client that deployed the stack reads it back with that service's own read, and the identifier
/// the stack publishes is the one that service answers for.
///
/// `Err` is that service's own refusal — a name it already holds, a status outside one of its
/// enums, an event-time feature absent from the definitions — which is what the resource fails
/// with, and what rolls the stack back.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let entity = kind.0;
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, entity)?;
    let mut request = declared_members(&resource.properties, entity.properties);
    if entity.identity != Identity::MintedArn {
        // The name the create is made under is CloudFormation's: the declared one where the
        // template states one, and the generated name the naming rules computed otherwise — which
        // is the name inside the identity this resource already carries ([`addressed_name`]).
        request.insert(
            entity.name_member.to_string(),
            Value::String(addressed_name(&resource.physical_resource_id, entity)),
        );
    }
    // "If you supply ModelPackageGroupName … you cannot supply a tag argument": a version
    // registered in a group takes the group's tags, so nothing is tagged onto one here.
    let tags_refused = entity.resource_type == SAGEMAKER_MODEL_PACKAGE
        && request.contains_key(MODEL_PACKAGE_GROUP_NAME);
    let tags = storable_tags(&resource.properties, propagated);
    if tags.is_empty() || tags_refused {
        request.remove(TAGS);
    } else {
        request.insert(TAGS.to_string(), key_value_tag_list(&tags));
    }
    let answered = call(ctx, region, entity.create, &Value::Object(request)).await?;
    // The ARN that service minted is the handle the stack publishes for the resource, so an answer
    // carrying none leaves nothing a client could call that service with: that is a FAILED create
    // rather than a resource reported created with no identity at all.
    let arn = text_member(&answered, entity.arn_member).ok_or_else(|| Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "SageMaker answered {} without a {}",
            entity.create, entity.arn_member
        ),
    })?;
    // What the resource PUBLISHES is what that service reports about it ([`reported_attributes`]),
    // read back through the owning read now that it exists, with the ARN that service answered
    // over the top: a client's `Fn::GetAtt` over one of these resources then reads the value that
    // service holds rather than nothing at all. A refusal of that read is the create's refusal —
    // nothing is passed off as created on an answer that service would not give.
    let addressed = match entity.identity {
        Identity::Name => addressed_name(&resource.physical_resource_id, entity),
        Identity::Arn | Identity::MintedArn => arn.clone(),
    };
    let mut attributes = describe(ctx, region, entity, &addressed)
        .await?
        .as_ref()
        .map_or_else(BTreeMap::new, reported_attributes);
    attributes.extend(crate::state::template::arn_attributes(
        &resource.resource_type,
        &arn,
    ));
    match entity.identity {
        // "Ref returns the name": the identity stays the one the resource was created under, which
        // is also the handle every call of that service on it takes.
        Identity::Name => Ok(Created::attributes(attributes)),
        // "Ref returns the Amazon Resource Name (ARN)": the ARN in force is the one that service
        // answered the create with — the same ARN the naming rules computed where the template
        // decided the name, and the only ARN there is where that service minted it.
        Identity::Arn | Identity::MintedArn => Ok(Created {
            physical_resource_id: Some(arn),
            attributes,
        }),
    }
}

/// Whether SageMaker reports the created resource ready.
///
/// A type whose create leaves the resource in a status it serves nothing in is ASKED about until
/// that service reports it in one of the statuses it serves it in; every other type is there the
/// moment its create answered, so nothing is asked about one. A resource in a status no wait brings
/// it out of fails the resource with the reason that service gives for it.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let entity = kind.0;
    let Some(rule) = entity.status.as_ref() else {
        return Ok(Readiness::Ready);
    };
    let Some(described) = describe(ctx, region, entity, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "SageMaker holds no {} {physical_resource_id}",
            entity.noun
        )));
    };
    let status = text_member(&described, rule.member).unwrap_or_default();
    if rule.ready.contains(&status.as_str()) {
        return Ok(Readiness::Ready);
    }
    if rule.coming_up.contains(&status.as_str()) {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(
        text_member(&described, FAILURE_REASON).unwrap_or_else(|| {
            format!(
                "SageMaker reports the {} {physical_resource_id} in status {status}",
                entity.noun
            )
        }),
    ))
}

/// The attributes SageMaker publishes for a resource it now reports ready.
///
/// The same reading its create's own answer was recorded through ([`reported_attributes`]), asked
/// again once that service reports the resource up: the members a description answers while the
/// resource is still coming up are the ones that service had then, and a value it fills in as it
/// brings the resource up (the status it settles in, the instant it finished) is the one a client's
/// `Fn::GetAtt` must read.
pub(super) async fn ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let entity = kind.0;
    let Some(described) = describe(ctx, region, entity, physical_resource_id).await? else {
        return Ok(BTreeMap::new());
    };
    Ok(reported_attributes(&described))
}

/// Every member of a description that carries ONE value, as the attribute a client reads off the
/// resource: a list- or object-valued member is not something `Fn::GetAtt` reports as a string
/// (the reading [`crate::state::template`] gives a declared property), and a member the read does
/// not carry is one the resource does not publish.
///
/// A member the owning model types as a TIMESTAMP is reported as the ISO-8601 instant
/// CloudFormation publishes one as ([`TIMESTAMP_MEMBERS`]), rather than as the seconds since the
/// epoch that service's own JSON wire carries it in.
fn reported_attributes(described: &Value) -> BTreeMap<String, String> {
    let Some(members) = described.as_object() else {
        return BTreeMap::new();
    };
    members
        .iter()
        .filter_map(|(member, value)| {
            if TIMESTAMP_MEMBERS.contains(&member.as_str()) {
                return crate::state::provisioner::instant_text(value)
                    .map(|instant| (member.clone(), instant));
            }
            let reported = match value {
                Value::String(text) if !text.is_empty() => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(flag) => flag.to_string(),
                _ => return None,
            };
            Some((member.clone(), reported))
        })
        .collect()
}

/// Whether SageMaker has finished removing a deleted resource.
///
/// Decided by READING the resource back: that service reports a feature group `Deleting` and goes on
/// answering reads of it until the removal is through, and the types whose delete takes the resource
/// away as it answers are gone by the first read. So a resource that service no longer holds is
/// gone, and one it still holds is still on its way out.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let entity = kind.0;
    let Some(described) = describe(ctx, region, entity, physical_resource_id).await? else {
        return Ok(Removal::Gone);
    };
    let status = entity
        .status
        .as_ref()
        .and_then(|rule| text_member(&described, rule.member))
        .unwrap_or_else(|| entity.noun.to_string());
    Ok(Removal::Pending(status))
}

/// Delete the resource a stack created, addressed by the identifier it publishes.
///
/// A resource SageMaker no longer holds is already in the state the delete asks for, decided by
/// READING the resource back rather than by matching the refusal's text: three of these types model
/// no not-found error at all and answer that service's `ValidationException` both for an identifier
/// it holds nothing under and for a request it refuses for another reason.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let entity = kind.0;
    let request = addressed(entity, &resource.physical_resource_id);
    let refusal = match call(ctx, region, entity.delete, &request).await {
        Ok(_) => return Ok(()),
        Err(refusal) => refusal,
    };
    if describe(ctx, region, entity, &resource.physical_resource_id)
        .await
        .is_ok_and(|held| held.is_none())
    {
        // SageMaker does not hold the resource, which is the state the delete asked for.
        return Ok(());
    }
    Err(refusal)
}

/// The resource's configuration as SageMaker reports it, for drift detection.
///
/// Each description answers the create's own members under those same names, so the answer maps onto
/// the property vocabulary one for one. A resource that service no longer holds was deleted, which
/// is what `None` says ([`super::ActualConfiguration::read`]).
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let entity = kind.0;
    let Some(described) = describe(ctx, region, entity, &resource.physical_resource_id).await?
    else {
        return Ok(None);
    };
    let mut configuration = Map::new();
    for property in entity.reported {
        if let Some(value) = described.get(*property).filter(|value| !value.is_null()) {
            configuration.insert((*property).to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(configuration)))
}

/// The request that addresses the ONE resource `physical_resource_id` identifies: the ARN itself
/// for the two whose ARN that service minted, and the NAME inside that ARN for the rest — the
/// identifier every call of that service on such a resource takes.
///
/// The one place this module turns a published identity back into a request, so a read and a delete
/// cannot come to address different resources.
fn addressed(entity: &Entity, physical_resource_id: &str) -> Value {
    let addressed = if entity.identity == Identity::MintedArn {
        physical_resource_id.to_string()
    } else {
        addressed_name(physical_resource_id, entity)
    };
    serde_json::json!({ entity.address_member: addressed })
}

/// The NAME the resource `physical_resource_id` is addressed by: the segment its own ARN carries
/// past `<kind>/`, read by the ONE reader of that form this crate has
/// ([`crate::state::provisioner::sagemaker_resources::addressed_name`], which the arms for the
/// resources of that same control plane read their identities with).
fn addressed_name(physical_resource_id: &str, entity: &Entity) -> String {
    crate::state::provisioner::sagemaker_resources::addressed_name(
        physical_resource_id,
        entity.arn_segment,
    )
}

/// The resource as SageMaker's own read of it reports it, or `None` for one that service no longer
/// holds.
async fn describe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    entity: &Entity,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = addressed(entity, physical_resource_id);
    match call(ctx, region, entity.describe, &request).await {
        Ok(described) => Ok(Some(described)),
        Err(refusal) if refusal.code == entity.absent_code => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// One call to Amazon SageMaker AI on the awsJson1_1 wire its model declares.
///
/// The wire identity is the catalogue's own reading of it
/// ([`crate::state::provisioner::SAGEMAKER_SIGNING_NAME`], that model's `sigv4Name` and service
/// shape), shared with the arms that call the same control plane, so the two cannot drift apart.
///
/// The refusal travels exactly as that service worded it: SageMaker's resource providers report its
/// own message ([`super::Owner::handler_message`]), so nothing is added around it here.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        SAGEMAKER_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{SAGEMAKER_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
}

/// The members of `members` a declaration states, as the request carries them.
///
/// The property and the member are the same name on both sides, so every value goes through as the
/// template wrote it and that service's own validation judges what it would judge for a client's own
/// call — with the two readings the head of this module records standing between: a member the
/// owning model types as a number or a boolean is read as that type, and a model card's `Content`
/// carries the JSON text of a declaration that states it as a document. A property declared as
/// `null` states no value at all, so it is left out rather than sent as a null member.
fn declared_members(properties: &Value, members: &[&str]) -> Map<String, Value> {
    let mut request = Map::new();
    for member in members {
        let Some(value) = properties.get(*member).filter(|value| !value.is_null()) else {
            continue;
        };
        let carried = if *member == MODEL_CARD_CONTENT {
            Value::String(policy_document_text(value))
        } else {
            modelled_declaration(member, value, &modelled_as)
        };
        request.insert((*member).to_string(), carried);
    }
    request
}

/// What Amazon SageMaker AI models the members of these creates as, where that is not text.
///
/// Source: those creates' own member types in that service's model — the marketplace-certification
/// flag, a training channel's and a hyper-parameter's "is it required", the distributed-training
/// flag, a feature group's online-store switch, its Glue-table switch and its provisioned
/// throughput, an app image's default user and group, and the instance counts, payload and volume
/// sizes and runtime bounds of the validation profiles an algorithm or a model package declares.
/// Every other member travels as the declaration wrote it.
fn modelled_as(member: &str) -> ModelledScalar {
    match member {
        "CertifyForMarketplace"
        | "DisableGlueTableCreation"
        | "EnableOnlineStore"
        | "IsRequired"
        | "IsTunable"
        | "SupportsDistributedTraining" => ModelledScalar::Boolean,
        "DefaultGid"
        | "DefaultUid"
        | "InstanceCount"
        | "MaxConcurrentTransforms"
        | "MaxPayloadInMB"
        | "MaxRuntimeInSeconds"
        | "ProvisionedReadCapacityUnits"
        | "ProvisionedWriteCapacityUnits"
        | "VolumeSizeInGB" => ModelledScalar::Number,
        _ => ModelledScalar::AsWritten,
    }
}

/// One text member of a document, or `None` where it carries none: a property a declaration states,
/// and a member an answer reports, are read the same way — the member has to be there and carry
/// characters to be a value at all.
fn text_member(document: &Value, member: &str) -> Option<String> {
    document
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The refusal for a declared property this module does not apply, naming which property it was:
/// refusing is what keeps a resource from being reported as created with less than its declaration
/// asked for.
fn refuse_unapplied_properties(
    properties: &Value,
    resource_type: &str,
    entity: &Entity,
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    let unapplied = properties
        .keys()
        .map(String::as_str)
        .find(|property| !entity.properties.contains(property));
    match unapplied {
        Some(property) => Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {resource_type}"
            ),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each of the type names this module owns resolves to its own row, and a type it does not
    /// own resolves to none.
    #[test]
    fn each_type_resolves_to_its_own_row() {
        for resource_type in EVERY_ENTITY_TYPE {
            let resolved = kind_of(resource_type);
            assert_eq!(
                resolved.map(|kind| kind.0.resource_type),
                Some(*resource_type),
                "case {resource_type:?}: expected the row of that type, got {resolved:?}"
            );
        }
        for other in [
            "AWS::SageMaker::Model",
            "AWS::SageMaker::Domain",
            "AWS::NotAService::NotAType",
        ] {
            let resolved = kind_of(other);
            assert!(
                resolved.is_none(),
                "case {other:?}: expected no row, got {resolved:?}"
            );
        }
    }

    /// RULE: a type this module registers is a type a template may DECLARE — a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with "Unrecognized
    /// resource types", so no stack could ever reach the arms that provision it — and it is a type
    /// something PROVISIONS.
    #[test]
    fn every_registered_type_is_recognized_and_provisioned() {
        for resource_type in EVERY_ENTITY_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
                 it does not"
            );
            let owner = super::super::owner_for(resource_type);
            assert!(
                owner.is_some(),
                "case {resource_type:?}: expected an owner that provisions it, got none"
            );
        }
    }

    /// RULE: the read and the delete of one of these resources address it by the identifier the
    /// stack publishes — the ARN for the two whose identity that service assigns, the resource's own
    /// name for the rest.
    #[test]
    fn a_resource_is_addressed_by_the_identifier_the_stack_publishes() {
        let rows = [
            (
                SAGEMAKER_EXPERIMENT,
                "arn:aws:sagemaker:us-east-1:000000000000:experiment/demo-experiment",
                serde_json::json!({ "ExperimentName": "demo-experiment" }),
            ),
            (
                SAGEMAKER_FEATURE_GROUP,
                "arn:aws:sagemaker:us-east-1:000000000000:feature-group/demo_feature_group",
                serde_json::json!({ "FeatureGroupName": "demo_feature_group" }),
            ),
            (
                SAGEMAKER_ARTIFACT,
                "arn:aws:sagemaker:us-east-1:000000000000:artifact/abcdef0123456789",
                serde_json::json!({
                    "ArtifactArn":
                        "arn:aws:sagemaker:us-east-1:000000000000:artifact/abcdef0123456789"
                }),
            ),
            (
                SAGEMAKER_MODEL_PACKAGE,
                "arn:aws:sagemaker:us-east-1:000000000000:model-package/demo-group/1",
                serde_json::json!({
                    "ModelPackageName":
                        "arn:aws:sagemaker:us-east-1:000000000000:model-package/demo-group/1"
                }),
            ),
        ];
        for (resource_type, physical_resource_id, expected) in rows {
            let kind = kind_of(resource_type).expect("the type is one of this module's");
            let actual = addressed(kind.0, physical_resource_id);
            assert_eq!(
                actual, expected,
                "case {resource_type:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: a declared property no call this module makes carries is refused, naming it; every
    /// property the type publishes is applied.
    #[test]
    fn a_property_no_call_carries_is_refused() {
        let kind = kind_of(SAGEMAKER_FEATURE_GROUP).expect("the type is one of this module's");
        let declared = serde_json::json!({
            "FeatureGroupName": "demo",
            "RecordIdentifierFeatureName": "id",
            "EventTimeFeatureName": "at",
            "FeatureDefinitions": [{ "FeatureName": "id", "FeatureType": "String" }],
            "NotAProperty": "x",
        });
        let refused = refuse_unapplied_properties(&declared, SAGEMAKER_FEATURE_GROUP, kind.0)
            .expect_err("an unpublished property is refused");
        assert!(
            refused.message.contains("NotAProperty"),
            "case \"an unpublished property\": expected the refusal to name it, got {refused:?}"
        );
        let applied = serde_json::json!({
            "FeatureGroupName": "demo",
            "RecordIdentifierFeatureName": "id",
            "EventTimeFeatureName": "at",
            "FeatureDefinitions": [{ "FeatureName": "id", "FeatureType": "String" }],
            "OnlineStoreConfig": { "EnableOnlineStore": "true" },
            "Tags": [{ "Key": "team", "Value": "ml" }],
        });
        let accepted = refuse_unapplied_properties(&applied, SAGEMAKER_FEATURE_GROUP, kind.0);
        assert!(
            accepted.is_ok(),
            "case \"every published property\": expected acceptance, got {accepted:?}"
        );
    }

    /// RULE: a member the owning model types as a number or a boolean reaches that service as that
    /// type, at every depth the declaration nests it, and a model card's content reaches it as the
    /// TEXT of the document a declaration states.
    #[test]
    fn a_declaration_reaches_that_service_in_the_types_its_model_states() {
        let feature_group =
            kind_of(SAGEMAKER_FEATURE_GROUP).expect("the type is one of this module's");
        let declared = serde_json::json!({
            "FeatureGroupName": "demo",
            "OnlineStoreConfig": { "EnableOnlineStore": "true" },
            "OfflineStoreConfig": { "DisableGlueTableCreation": "false" },
            "ThroughputConfig": { "ProvisionedReadCapacityUnits": "100" },
        });
        let request = declared_members(&declared, feature_group.0.properties);
        assert_eq!(
            request.get("OnlineStoreConfig"),
            Some(&serde_json::json!({ "EnableOnlineStore": true })),
            "case \"a quoted boolean\": expected the boolean it spells, got {:?}",
            request.get("OnlineStoreConfig")
        );
        assert_eq!(
            request.get("OfflineStoreConfig"),
            Some(&serde_json::json!({ "DisableGlueTableCreation": false })),
            "case \"a quoted false\": expected the boolean it spells, got {:?}",
            request.get("OfflineStoreConfig")
        );
        assert_eq!(
            request.get("ThroughputConfig"),
            Some(&serde_json::json!({ "ProvisionedReadCapacityUnits": 100 })),
            "case \"a quoted number\": expected the number it spells, got {:?}",
            request.get("ThroughputConfig")
        );
        let model_card = kind_of(SAGEMAKER_MODEL_CARD).expect("the type is one of this module's");
        let card = serde_json::json!({
            "ModelCardName": "demo",
            "Content": { "model_overview": { "model_name": "demo" } },
            "ModelCardStatus": "Draft",
        });
        let request = declared_members(&card, model_card.0.properties);
        assert_eq!(
            request.get(MODEL_CARD_CONTENT),
            Some(&Value::String(
                "{\"model_overview\":{\"model_name\":\"demo\"}}".to_string()
            )),
            "case \"a declared document\": expected its JSON text, got {:?}",
            request.get(MODEL_CARD_CONTENT)
        );
    }
}
