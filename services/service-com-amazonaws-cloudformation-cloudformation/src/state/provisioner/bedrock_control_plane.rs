// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the rest of Amazon Bedrock's OWN control plane: the
//! immutable VERSION of a guardrail, the account-level ENFORCED guardrail configuration, the
//! RESOURCE POLICY attached to one of that service's resources, an AUTOMATED REASONING
//! POLICY, an immutable VERSION of one, and an INTELLIGENT PROMPT ROUTER. One file of
//! [`super`]'s per-type arms, dispatched to by its `Provisioner::BedrockControlPlaneResource`
//! variant, which carries which of the six the declaration is ([`Resource`]) — beside the
//! guardrail arms and the application-inference-profile arms of the same control plane
//! ([`super::bedrock_guardrails`], [`super::bedrock_inference_profiles`]).
//!
//! ## Why each resource is really created
//!
//! Every one of them is a resource a client calls Amazon Bedrock about after the stack is
//! deployed: a guardrail version is the numbered revision `InvokeModel` and `ApplyGuardrail`
//! name as their `guardrailVersion`, the enforced guardrail configuration is what that
//! service applies to the account's inference whether a caller asked for a guardrail or not,
//! a resource policy is the document that decides who may use the resource it is attached
//! to, an automated reasoning policy and its versions are what a guardrail's automated
//! reasoning configuration names, and a prompt router is what `Converse` addresses as its
//! `modelId`. A stack that reported one created while nothing created it publishes a handle
//! that resolves to nothing, so the first call a client makes on the deployed stack fails.
//!
//! ## Where each identity comes from
//!
//! Five of the six are identified by something Amazon Bedrock MINTS, so the create's own
//! answer is the identity in force and the stand-in the naming rules computed is only what a
//! reference was resolved against until then
//! ([`crate::state::template::identity_is_service_assigned`]):
//!
//! * a guardrail VERSION by the guardrail's `guardrailId` together with the number that
//!   service allocated for the cut, which are exactly the two labels `GetGuardrail` and
//!   `DeleteGuardrail` address one revision by, joined into this resource's physical id
//!   ([`crate::state::template::bedrock_guardrail_version_identity`]);
//! * the ENFORCED guardrail configuration by the `configId`
//!   `PutEnforcedGuardrailConfiguration` answered, which `DeleteEnforcedGuardrailConfiguration`
//!   takes as its only label;
//! * an automated reasoning POLICY by the `policyArn` its create minted (whose resource
//!   segment is twelve characters of `[a-z0-9]` that service drew), and one of its VERSIONS by
//!   the same ARN with the `:<version>` suffix that create numbered — the ARN every read,
//!   write and delete of that revision takes;
//! * a prompt ROUTER by the `promptRouterArn` its create minted, which `GetPromptRouter` and
//!   `DeletePromptRouter` each address one by.
//!
//! The RESOURCE POLICY is the exception: it is a document attached to another resource and
//! Amazon Bedrock mints no identifier for one — `PutResourcePolicy`, `GetResourcePolicy` and
//! `DeleteResourcePolicy` each address one by the `resourceArn` of the resource it is on — so
//! the ARN the declaration states IS this resource's physical id.
//!
//! ## What the declaration is
//!
//! Each property is the member of the same name with a lower-cased initial, all the way down
//! (`GuardrailInferenceConfig.GuardrailVersion` is
//! `guardrailInferenceConfig.guardrailVersion`, `RoutingCriteria.ResponseQualityDifference`
//! is `routingCriteria.responseQualityDifference`), so a declared configuration document IS
//! the request once its names are re-cased ([`camel_cased`]). Two properties are not that
//! relation and are mapped on their own: the KMS key an automated reasoning policy is
//! encrypted with, which the type states by ARN while the create's member is the key
//! IDENTIFIER, and a resource policy's own document, which `ResourcePolicyDocument` declares
//! as a STRING of up to 20480 characters — so a declaration that writes it as a JSON document
//! reaches that member as the document's own text, through the one JSON-to-text rule this
//! catalogue has ([`document_text`]).
//!
//! The declared `Tags` reach each create that takes them as the `TagList` of `{key, value}`
//! structures its own `tags` member takes, so they travel beside the ones CloudFormation
//! gives the resource ([`tags_of`]).

use super::*;

use crate::state::template::{
    bedrock_guardrail_version_identity, bedrock_guardrail_version_identity_parts,
    bedrock_policy_version_identity, bedrock_policy_version_identity_parts,
    BEDROCK_AUTOMATED_REASONING_POLICY, BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
    BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION, BEDROCK_ENFORCED_GUARDRAIL_CONFIG_ID_ATTRIBUTE,
    BEDROCK_GUARDRAIL_VERSION, BEDROCK_INTELLIGENT_PROMPT_ROUTER, BEDROCK_POLICY_ARN_ATTRIBUTE,
    BEDROCK_PROMPT_ROUTER_ARN_ATTRIBUTE, BEDROCK_RESOURCE_POLICY,
};

/// Which resource of this part of Amazon Bedrock's control plane a declaration is, carried by
/// the one `Provisioner` variant these arms are reached through so the six share one set of
/// arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Bedrock::GuardrailVersion`.
    GuardrailVersion,
    /// `AWS::Bedrock::EnforcedGuardrailConfiguration`.
    EnforcedGuardrailConfiguration,
    /// `AWS::Bedrock::ResourcePolicy`: a DOCUMENT attached to one of that control plane's
    /// resources rather than a resource of its own.
    AttachedPolicy,
    /// `AWS::Bedrock::AutomatedReasoningPolicy`.
    AutomatedReasoningPolicy,
    /// `AWS::Bedrock::AutomatedReasoningPolicyVersion`.
    AutomatedReasoningPolicyVersion,
    /// `AWS::Bedrock::IntelligentPromptRouter`.
    IntelligentPromptRouter,
}

/// Which resource of this family `resource_type` is, or `None` for a type that is not one of
/// them.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue, the primary-identifier table and the provisioning arms cannot disagree about
/// which type is which resource.
pub(in crate::state) fn control_plane_resource_of(resource_type: &str) -> Option<Resource> {
    let resource = match resource_type {
        BEDROCK_GUARDRAIL_VERSION => Resource::GuardrailVersion,
        BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION => Resource::EnforcedGuardrailConfiguration,
        BEDROCK_RESOURCE_POLICY => Resource::AttachedPolicy,
        BEDROCK_AUTOMATED_REASONING_POLICY => Resource::AutomatedReasoningPolicy,
        BEDROCK_AUTOMATED_REASONING_POLICY_VERSION => Resource::AutomatedReasoningPolicyVersion,
        BEDROCK_INTELLIGENT_PROMPT_ROUTER => Resource::IntelligentPromptRouter,
        _ => return None,
    };
    Some(resource)
}

/// The collections these arms are bound to, from each operation's own `@http` binding: a
/// guardrail's revisions are cut under the guardrail itself
/// (`POST /guardrails/{guardrailIdentifier}`), the account's enforced configuration is one
/// resource of its own (`PUT /enforcedGuardrailsConfiguration`), a resource policy is attached
/// under `/resource-policy`, an automated reasoning policy under
/// `/automated-reasoning-policies` and a prompt router under `/prompt-routers`.
const ENFORCED_GUARDRAILS_URI: &str = "/enforcedGuardrailsConfiguration";
const RESOURCE_POLICY_URI: &str = "/resource-policy";
const AUTOMATED_REASONING_POLICIES_URI: &str = "/automated-reasoning-policies";
const PROMPT_ROUTERS_URI: &str = "/prompt-routers";

/// The `@httpQuery` member `DeleteGuardrail` selects ONE numbered revision with; without it
/// the delete takes the whole guardrail.
const GUARDRAIL_VERSION_QUERY: &str = "guardrailVersion";

/// The operations these arms call, as Amazon Bedrock's own model names them.
///
/// The name travels with every call ([`call_bedrock`]) because this signing name is shared by
/// several services of the Bedrock family, and the SDK diagnostic a refused call is reported
/// with is the CALLED service's — which only the operation says
/// ([`crate::state::provisioning::sdk_diagnostics`]).
const CREATE_GUARDRAIL_VERSION: &str = "CreateGuardrailVersion";
const GET_GUARDRAIL: &str = "GetGuardrail";
const DELETE_GUARDRAIL: &str = "DeleteGuardrail";
const PUT_ENFORCED_GUARDRAIL_CONFIGURATION: &str = "PutEnforcedGuardrailConfiguration";
const LIST_ENFORCED_GUARDRAILS_CONFIGURATION: &str = "ListEnforcedGuardrailsConfiguration";
const DELETE_ENFORCED_GUARDRAIL_CONFIGURATION: &str = "DeleteEnforcedGuardrailConfiguration";
const PUT_RESOURCE_POLICY: &str = "PutResourcePolicy";
const GET_RESOURCE_POLICY: &str = "GetResourcePolicy";
const DELETE_RESOURCE_POLICY: &str = "DeleteResourcePolicy";
const CREATE_POLICY: &str = "CreateAutomatedReasoningPolicy";
const GET_POLICY: &str = "GetAutomatedReasoningPolicy";
const UPDATE_POLICY: &str = "UpdateAutomatedReasoningPolicy";
const DELETE_POLICY: &str = "DeleteAutomatedReasoningPolicy";
const CREATE_POLICY_VERSION: &str = "CreateAutomatedReasoningPolicyVersion";
const CREATE_PROMPT_ROUTER: &str = "CreatePromptRouter";
const GET_PROMPT_ROUTER: &str = "GetPromptRouter";
const DELETE_PROMPT_ROUTER: &str = "DeletePromptRouter";

/// The property an `AWS::Bedrock::GuardrailVersion` states the guardrail it cuts a revision
/// of, which is also the member `CreateGuardrailVersion` takes that guardrail as (its
/// `@httpLabel`).
const GUARDRAIL_IDENTIFIER_PROPERTY: &str =
    crate::state::template::BEDROCK_GUARDRAIL_IDENTIFIER_PROPERTY;

/// The members `CreateGuardrailVersion` takes beside the guardrail it cuts from: the
/// description of the cut, which is the type's one writable property.
const GUARDRAIL_VERSION_MEMBERS: &[(&str, &str)] = &[("Description", "description")];

/// The property an `AWS::Bedrock::ResourcePolicy` states the resource it is attached to, and
/// the ones it states the document itself in — the two members `PutResourcePolicy` takes.
///
/// The document's property is read under any spelling a resource-policy type publishes for the
/// one document its API member carries: the member's own name upper-initialled, the shorter
/// `Policy` the resource policy of the Bedrock AgentCore registry publishes, and the
/// `PolicyDocument` the IAM-shaped types spell it as. Each states the same document, and the
/// member it reaches is the one `PutResourcePolicy` declares.
const RESOURCE_ARN_PROPERTY: &str = crate::state::template::BEDROCK_RESOURCE_ARN_PROPERTY;
const RESOURCE_POLICY_PROPERTIES: &[&str] = &[
    crate::state::template::BEDROCK_RESOURCE_POLICY_PROPERTY,
    "Policy",
    "PolicyDocument",
];
const RESOURCE_ARN_MEMBER: &str = "resourceArn";
const RESOURCE_POLICY_MEMBER: &str = "resourcePolicy";

/// The property an `AWS::Bedrock::AutomatedReasoningPolicyVersion` states the policy it is a
/// version of, which `CreateAutomatedReasoningPolicyVersion` takes as its `@httpLabel`, and
/// the concurrency token that create takes beside it.
const POLICY_ARN_PROPERTY: &str = crate::state::template::BEDROCK_POLICY_ARN_PROPERTY;
const LAST_UPDATED_HASH_PROPERTY: &str =
    crate::state::template::BEDROCK_LAST_UPDATED_HASH_PROPERTY;
const LAST_UPDATED_HASH_MEMBER: &str = "lastUpdatedDefinitionHash";

/// The path segment one policy's versions are cut under
/// (`POST /automated-reasoning-policies/{policyArn}/versions`), and the separator a numbered
/// version is addressed after the policy's own ARN with, as `AutomatedReasoningPolicyArn`'s
/// pattern spells it (`automated-reasoning-policy/<id>:<version>`).
const POLICY_VERSIONS_SEGMENT: &str = "versions";
const POLICY_VERSION_SEPARATOR: &str =
    crate::state::template::BEDROCK_POLICY_VERSION_SEPARATOR;

/// The member of the put that states the whole account-level enforcement, and the property an
/// `AWS::Bedrock::EnforcedGuardrailConfiguration` states it in where the type wraps it rather
/// than declaring its members flat. That configuration is the put's ONLY member beside the
/// `configId` Amazon Bedrock mints, so a declaration that states no wrapper states the
/// configuration itself.
const ENFORCED_GUARDRAIL_CONFIG_MEMBER: &str = "guardrailInferenceConfig";
const ENFORCED_GUARDRAIL_CONFIG_PROPERTY: &str = "GuardrailInferenceConfig";

/// The member the account's enforced configuration is held under, which is Amazon Bedrock's to
/// mint: a create lets that service decide it and an update addresses the one the stack
/// installed.
const CONFIG_ID_MEMBER: &str = "configId";

/// The property an automated reasoning policy names the KMS key it is encrypted with, and the
/// member its create takes it as: the type publishes the key's ARN while the operation's
/// member is the key IDENTIFIER (`kmsKeyId`, whose pattern admits an ARN, a key id or an
/// alias), so this is the one property of that type whose member name is not its own
/// lower-initial spelling.
const KMS_KEY_PROPERTY: &str = "kmsKeyArn";
const KMS_KEY_MEMBER: &str = "kmsKeyId";

/// The member the whole declared policy definition reaches both the create and the update of
/// an automated reasoning policy as.
const POLICY_DEFINITION_MEMBER: &str = "policyDefinition";

/// The members `CreateAutomatedReasoningPolicy` and `UpdateAutomatedReasoningPolicy` share
/// beside that definition: the policy's name and its description.
const NAME_MEMBER: &str = "name";
const DESCRIPTION_MEMBER: &str = "description";

/// The member `CreatePromptRouter` takes the router's name in, which is the one member
/// CloudFormation decides when the declaration states none.
const PROMPT_ROUTER_NAME_MEMBER: &str = "promptRouterName";
const PROMPT_ROUTER_NAME_PROPERTY: &str =
    crate::state::template::BEDROCK_PROMPT_ROUTER_NAME_PROPERTY;

/// The member the declared `Tags` list reaches each create that takes one as — its own
/// `tags`, a `TagList` whose `Tag` spells its members `key` and `value`
/// ([`LOWER_CASED_TAG`]).
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` each create of this family carries, and how many characters the
/// token this provisioner sends has.
///
/// Derived from the resource's own computed physical id, so the same declaration of the same
/// stack asks for the same resource rather than a second one. DERIVED rather than sent as
/// that id: the member admits at most 256 characters of `[-a-zA-Z0-9]`, which an ARN's `:`
/// and `/` are outside of.
const CLIENT_TOKEN_MEMBER: &str = "clientRequestToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The members an answered guardrail revision reports, as (attribute, member): the id of the
/// guardrail it belongs to and the number Amazon Bedrock allocated for the cut, read off that
/// create's own answer. The ARN reaches the resource off the guardrail's own read, beside
/// them.
const GUARDRAIL_VERSION_ATTRIBUTES: &[(&str, &str)] = &[
    (GUARDRAIL_ID_ATTRIBUTE, "guardrailId"),
    (VERSION_ATTRIBUTE, "version"),
];
const GUARDRAIL_ID_ATTRIBUTE: &str = "GuardrailId";
const GUARDRAIL_ARN_ATTRIBUTE: &str = "GuardrailArn";
const VERSION_ATTRIBUTE: &str = "Version";

/// The members the account's enforced guardrail configuration reports, as (attribute,
/// member): the `configId` Amazon Bedrock holds it under and the caller and instant of the
/// put that installed it, which is what the put itself answers.
const ENFORCED_GUARDRAIL_ATTRIBUTES: &[(&str, &str)] = &[
    (BEDROCK_ENFORCED_GUARDRAIL_CONFIG_ID_ATTRIBUTE, CONFIG_ID_MEMBER),
    ("UpdatedAt", "updatedAt"),
    ("UpdatedBy", "updatedBy"),
];

/// The rest of what that configuration publishes, as (attribute, member): the guardrail it
/// enforces and the revision of it, the caller and instant of the install and the kind of
/// owner it is held for — none of which the put answers, so each is read off that service's own
/// report of the configuration the put just installed.
const ENFORCED_GUARDRAIL_READ_ATTRIBUTES: &[(&str, &str)] = &[
    ("CreatedAt", "createdAt"),
    ("CreatedBy", "createdBy"),
    ("GuardrailArn", "guardrailArn"),
    ("GuardrailId", "guardrailId"),
    ("GuardrailVersion", "guardrailVersion"),
    ("Owner", "owner"),
    ("UpdatedAt", "updatedAt"),
    ("UpdatedBy", "updatedBy"),
];

/// The members an answered automated reasoning policy reports, as (attribute, member): the
/// ARN that service minted, the revision the create opened, the hash of the definition it was
/// created with and the two instants of its clock.
const POLICY_ATTRIBUTES: &[(&str, &str)] = &[
    (POLICY_ARN_ATTRIBUTE, "policyArn"),
    (VERSION_ATTRIBUTE, "version"),
    (DEFINITION_HASH_ATTRIBUTE, "definitionHash"),
    ("CreatedAt", "createdAt"),
    ("UpdatedAt", "updatedAt"),
];
const POLICY_ARN_ATTRIBUTE: &str = BEDROCK_POLICY_ARN_ATTRIBUTE;
const POLICY_ID_ATTRIBUTE: &str = "PolicyId";
const DEFINITION_HASH_ATTRIBUTE: &str = "DefinitionHash";

/// The members an answered policy VERSION reports, as (attribute, member): the versioned ARN
/// that create answered, the number it allocated, the hash of the definition it froze and the
/// instant of the cut.
const POLICY_VERSION_ATTRIBUTES: &[(&str, &str)] = &[
    (POLICY_ARN_ATTRIBUTE, "policyArn"),
    (VERSION_ATTRIBUTE, "version"),
    (DEFINITION_HASH_ATTRIBUTE, "definitionHash"),
    ("CreatedAt", "createdAt"),
];

/// The members Amazon Bedrock's own report of a prompt router carries, as (attribute,
/// member): the ARN it minted, the status and the kind it classified the router as, and the
/// two instants of its clock.
const PROMPT_ROUTER_ATTRIBUTES: &[(&str, &str)] = &[
    (PROMPT_ROUTER_ARN_ATTRIBUTE, "promptRouterArn"),
    ("Status", "status"),
    ("Type", "type"),
    ("CreatedAt", "createdAt"),
    ("UpdatedAt", "updatedAt"),
];
const PROMPT_ROUTER_ARN_ATTRIBUTE: &str = BEDROCK_PROMPT_ROUTER_ARN_ATTRIBUTE;

/// Create the resource one declaration of this family asks for, in Amazon Bedrock's own
/// control plane — so a client that read the handle out of the stack's outputs finds the
/// resource in that service's own read.
pub(super) async fn create_bedrock_control_plane_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    match resource_kind {
        Resource::GuardrailVersion => create_guardrail_version(ctx, region, resource).await,
        Resource::EnforcedGuardrailConfiguration => {
            put_enforced_guardrail_configuration(ctx, region, &resource.properties, None).await
        }
        Resource::AttachedPolicy => {
            put_resource_policy(ctx, region, &resource.properties).await
        }
        Resource::AutomatedReasoningPolicy => {
            create_automated_reasoning_policy(ctx, region, resource, propagated).await
        }
        Resource::AutomatedReasoningPolicyVersion => {
            create_automated_reasoning_policy_version(ctx, region, resource, propagated).await
        }
        Resource::IntelligentPromptRouter => {
            create_prompt_router(ctx, region, resource, propagated).await
        }
    }
}

/// Apply a CHANGED declaration to the resource the stack already has, through the call that
/// rewrites one in place; `Ok(None)` where this family publishes no such call, which is what
/// leaves a changed declaration to the replacement the type's create-only properties already
/// ask for ([`crate::state::template::replacement_properties`]).
pub(super) async fn update_bedrock_control_plane_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    match resource_kind {
        // The put "creates or replaces" the account's one configuration, addressed by the
        // `configId` it already holds, so a changed declaration reaches it in place.
        Resource::EnforcedGuardrailConfiguration => put_enforced_guardrail_configuration(
            ctx,
            region,
            declared,
            Some(&resource.physical_resource_id),
        )
        .await
        .map(Some),
        // The put REPLACES the document on the resource it is attached to, which is what a
        // changed policy document asks for.
        Resource::AttachedPolicy => put_resource_policy(ctx, region, declared).await.map(Some),
        // `UpdateAutomatedReasoningPolicy` takes the policy's whole definition beside its
        // name and description, so a changed declaration is applied to the policy the stack
        // created rather than replacing it.
        Resource::AutomatedReasoningPolicy => {
            update_automated_reasoning_policy(ctx, region, resource, declared).await
        }
        // A cut guardrail revision, a cut policy version and a prompt router are each in the
        // position a snapshot is: Amazon Bedrock publishes no call that rewrites one, so
        // every property of those types is create-only and a changed declaration replaces
        // the resource instead of reaching an arm here.
        Resource::GuardrailVersion
        | Resource::AutomatedReasoningPolicyVersion
        | Resource::IntelligentPromptRouter => Ok(None),
    }
}

/// Delete the resource a stack created, by the identity it was created under — this
/// resource's physical id. One Amazon Bedrock no longer holds (`ResourceNotFoundException`,
/// judged on the CODE and never on a message that carries the request's own values) is
/// already in the state the delete asks for.
pub(super) async fn delete_bedrock_control_plane_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (operation, method, uri) = match resource_kind {
        Resource::GuardrailVersion => match bedrock_guardrail_version_identity_parts(
            physical_resource_id,
        ) {
            Some((guardrail_id, version)) => (
                DELETE_GUARDRAIL,
                "DELETE",
                guardrail_revision_uri(guardrail_id, version),
            ),
            // A physical id that is not the pair the create answered addresses no revision,
            // so there is nothing to take away.
            None => return Ok(()),
        },
        Resource::EnforcedGuardrailConfiguration => (
            DELETE_ENFORCED_GUARDRAIL_CONFIGURATION,
            "DELETE",
            format!(
                "{ENFORCED_GUARDRAILS_URI}/{}",
                percent_encoded(physical_resource_id)
            ),
        ),
        Resource::AttachedPolicy => (
            DELETE_RESOURCE_POLICY,
            "DELETE",
            format!(
                "{RESOURCE_POLICY_URI}/{}",
                percent_encoded(physical_resource_id)
            ),
        ),
        Resource::AutomatedReasoningPolicy => {
            (DELETE_POLICY, "DELETE", policy_uri(physical_resource_id))
        }
        // A VERSION is addressed by the versioned ARN its two identity parts make.
        Resource::AutomatedReasoningPolicyVersion => match versioned_policy_arn(
            physical_resource_id,
        ) {
            Some(versioned) => (DELETE_POLICY, "DELETE", policy_uri(&versioned)),
            None => return Ok(()),
        },
        Resource::IntelligentPromptRouter => (
            DELETE_PROMPT_ROUTER,
            "DELETE",
            prompt_router_uri(physical_resource_id),
        ),
    };
    match call_bedrock(ctx, region, operation, method, &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == BEDROCK_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Amazon Bedrock reports it, for drift detection: that
/// service's own read, addressed by the identity that is this resource's physical id. One it
/// no longer holds was deleted, which is what `None` reports.
///
/// A property the read does not report is not evidence of anything ([`super::drift`]), which
/// is why the account's enforced configuration reports the guardrail it enforces and nothing
/// else, and why a resource policy reports no document at all: that service stores the
/// document CANONICALISED, so comparing it against the text a declaration wrote would report
/// a difference the deployment did not make.
pub(super) async fn describe_bedrock_control_plane_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match resource_kind {
        Resource::GuardrailVersion => {
            let Some((guardrail_id, version)) =
                bedrock_guardrail_version_identity_parts(physical_resource_id)
            else {
                return Ok(None);
            };
            let uri = guardrail_revision_uri(guardrail_id, version);
            Ok(read_or_gone(ctx, region, GET_GUARDRAIL, &uri)
                .await?
                .map(|answer| reported_as_properties(&answer, &[("Description", "description")])))
        }
        Resource::EnforcedGuardrailConfiguration => {
            Ok(installed_enforced_configuration(ctx, region, physical_resource_id)
                .await?
                .map(|config| reported_as_properties(&config, &[])))
        }
        Resource::AttachedPolicy => {
            let uri = format!(
                "{RESOURCE_POLICY_URI}/{}",
                percent_encoded(physical_resource_id)
            );
            Ok(read_or_gone(ctx, region, GET_RESOURCE_POLICY, &uri)
                .await?
                .map(|_| Value::Object(Map::new())))
        }
        Resource::AutomatedReasoningPolicy => Ok(read_or_gone(
            ctx,
            region,
            GET_POLICY,
            &policy_uri(physical_resource_id),
        )
        .await?
        .map(|answer| {
            reported_as_properties(
                &answer,
                &[("Name", NAME_MEMBER), ("Description", DESCRIPTION_MEMBER)],
            )
        })),
        Resource::AutomatedReasoningPolicyVersion => {
            let Some(versioned) = versioned_policy_arn(physical_resource_id) else {
                return Ok(None);
            };
            Ok(read_or_gone(ctx, region, GET_POLICY, &policy_uri(&versioned))
                .await?
                .map(|answer| {
                    reported_as_properties(
                        &answer,
                        &[(LAST_UPDATED_HASH_PROPERTY, "definitionHash")],
                    )
                }))
        }
        Resource::IntelligentPromptRouter => Ok(read_or_gone(
            ctx,
            region,
            GET_PROMPT_ROUTER,
            &prompt_router_uri(physical_resource_id),
        )
        .await?
        .map(|answer| {
            reported_as_properties(
                &answer,
                &[
                    (PROMPT_ROUTER_NAME_PROPERTY, PROMPT_ROUTER_NAME_MEMBER),
                    ("Description", DESCRIPTION_MEMBER),
                ],
            )
        })),
    }
}

/// Cut the numbered revision an `AWS::Bedrock::GuardrailVersion` declares, through
/// `CreateGuardrailVersion` — so a client that invokes a model with the `Version` the stack
/// publishes is really evaluated against the policies the guardrail carried when the cut was
/// made.
///
/// The identity is Amazon Bedrock's: the guardrail's id and the number it allocated are the
/// two labels every later call on the revision binds, so this resource's physical id is the
/// two joined. The guardrail's ARN reaches the resource off that service's own read of the
/// revision the cut just made, never rebuilt here.
async fn create_guardrail_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let properties = declared_members(&resource.properties);
    let Some(guardrail) = properties
        .get(GUARDRAIL_IDENTIFIER_PROPERTY)
        .and_then(scalar_text)
        .filter(|stated| !stated.is_empty())
    else {
        // The guardrail a revision is cut from is the one member the declaration must state:
        // without it there is no guardrail to cut, so this is a failed create rather than a
        // call made against no resource.
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "the declaration states no {GUARDRAIL_IDENTIFIER_PROPERTY} for the guardrail \
                 version to be cut from"
            ),
        });
    };
    let mut request = Map::new();
    copy_members(&properties, GUARDRAIL_VERSION_MEMBERS, &mut request);
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let answered = call_bedrock(
        ctx,
        region,
        CREATE_GUARDRAIL_VERSION,
        "POST",
        &guardrail_uri(&guardrail),
        Some(&Value::Object(request)),
    )
    .await?;
    let mut attributes = reported_attributes(&answered, GUARDRAIL_VERSION_ATTRIBUTES);
    let (Some(guardrail_id), Some(version)) = (
        attributes.get(GUARDRAIL_ID_ATTRIBUTE).cloned(),
        attributes.get(VERSION_ATTRIBUTE).cloned(),
    ) else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Bedrock control plane answered a cut guardrail version \
                      without a guardrail id and a version"
                .to_string(),
        });
    };
    let uri = guardrail_revision_uri(&guardrail_id, &version);
    if let Some(revision) = read_or_gone(ctx, region, GET_GUARDRAIL, &uri).await? {
        if let Some(arn) = reported_text(&revision, "guardrailArn") {
            attributes.insert(GUARDRAIL_ARN_ATTRIBUTE.to_string(), arn);
        }
    }
    Ok(Created {
        physical_resource_id: Some(bedrock_guardrail_version_identity(&guardrail_id, &version)),
        attributes,
    })
}

/// Install the account's enforced guardrail configuration, through
/// `PutEnforcedGuardrailConfiguration` — so an invocation the account makes is really guarded
/// by the guardrail revision the template declared, whether the caller asked for one or not.
///
/// `installed` is the `configId` the account already holds this configuration under, which the
/// put addresses on an UPDATE; a create states none, so that service either keeps the id of
/// the configuration in force or mints one.
async fn put_enforced_guardrail_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
    installed: Option<&str>,
) -> Result<Created, Refusal> {
    let properties = declared_members(declared);
    // The put's one configuration member is the whole request beside the `configId`, so the
    // declaration states it either under the member's own name or as its members flat — and
    // the `ConfigId` is Amazon Bedrock's rather than a member of that configuration.
    let config = match properties.get(ENFORCED_GUARDRAIL_CONFIG_PROPERTY) {
        Some(wrapped) => camel_cased(wrapped, 0)?,
        None => {
            let mut flat = properties.clone();
            flat.remove(BEDROCK_ENFORCED_GUARDRAIL_CONFIG_ID_ATTRIBUTE);
            camel_cased(&Value::Object(flat), 0)?
        }
    };
    let mut request = Map::new();
    request.insert(ENFORCED_GUARDRAIL_CONFIG_MEMBER.to_string(), config);
    // A create lets that service decide the id; an update addresses the configuration the
    // stack already installed.
    if let Some(config_id) = installed {
        request.insert(
            CONFIG_ID_MEMBER.to_string(),
            Value::String(config_id.to_string()),
        );
    }
    let answered = call_bedrock(
        ctx,
        region,
        PUT_ENFORCED_GUARDRAIL_CONFIGURATION,
        "PUT",
        ENFORCED_GUARDRAILS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let mut attributes = reported_attributes(&answered, ENFORCED_GUARDRAIL_ATTRIBUTES);
    let Some(config_id) = attributes
        .get(BEDROCK_ENFORCED_GUARDRAIL_CONFIG_ID_ATTRIBUTE)
        .cloned()
    else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Bedrock control plane answered an enforced guardrail \
                      configuration without a configuration id"
                .to_string(),
        });
    };
    // What the configuration reports beside the id and the put's own caller and instant is
    // that service's: read off its own report of the configuration the put just installed,
    // never recomputed here.
    if let Some(installed) = installed_enforced_configuration(ctx, region, &config_id).await? {
        attributes.extend(reported_attributes(
            &installed,
            ENFORCED_GUARDRAIL_READ_ATTRIBUTES,
        ));
    }
    Ok(Created {
        physical_resource_id: Some(config_id),
        attributes,
    })
}

/// Attach the document an `AWS::Bedrock::ResourcePolicy` declares to the resource its
/// `ResourceArn` names, through `PutResourcePolicy` — so a principal the policy allows really
/// reaches the resource and `GetResourcePolicy` answers with the document the template
/// declared.
///
/// The ARN the declaration states IS this resource's physical id: Amazon Bedrock mints no
/// identifier for a policy, every call on one addressing it by the resource it is attached to.
async fn put_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
) -> Result<Created, Refusal> {
    let properties = declared_members(declared);
    let resource_arn = properties
        .get(RESOURCE_ARN_PROPERTY)
        .and_then(scalar_text)
        .unwrap_or_default();
    let mut request = Map::new();
    request.insert(
        RESOURCE_ARN_MEMBER.to_string(),
        Value::String(resource_arn.clone()),
    );
    if let Some(document) = RESOURCE_POLICY_PROPERTIES
        .iter()
        .find_map(|property| properties.get(*property).and_then(document_text))
    {
        request.insert(RESOURCE_POLICY_MEMBER.to_string(), Value::String(document));
    }
    call_bedrock(
        ctx,
        region,
        PUT_RESOURCE_POLICY,
        "POST",
        RESOURCE_POLICY_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created {
        physical_resource_id: Some(resource_arn),
        attributes: BTreeMap::new(),
    })
}

/// Create the automated reasoning policy an `AWS::Bedrock::AutomatedReasoningPolicy` declares,
/// through `CreateAutomatedReasoningPolicy` — so a guardrail whose automated reasoning
/// configuration names the ARN the stack publishes really validates against the rules the
/// template declared.
///
/// The identity is Amazon Bedrock's: the `policyArn` it minted becomes this resource's
/// physical id — the primary identifier of the type, and the handle every call on the policy
/// takes — and the revision, the definition hash and the instants it answered are the
/// resource's attributes, read off that create's answer and off that service's own report of
/// the policy it just made.
async fn create_automated_reasoning_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = policy_members(&resource.properties)?;
    // A declaration that states no name is deployed under the name CloudFormation computed
    // for it, which is this resource's physical id until that service assigns one.
    if !request.contains_key(NAME_MEMBER) {
        request.insert(
            NAME_MEMBER.to_string(),
            Value::String(resource.physical_resource_id.clone()),
        );
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, LOWER_CASED_TAG));
    }
    let answered = call_bedrock(
        ctx,
        region,
        CREATE_POLICY,
        "POST",
        AUTOMATED_REASONING_POLICIES_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let mut attributes = reported_attributes(&answered, POLICY_ATTRIBUTES);
    let Some(arn) = attributes.get(POLICY_ARN_ATTRIBUTE).cloned() else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Bedrock control plane answered a created automated reasoning \
                      policy without an ARN"
                .to_string(),
        });
    };
    // The `policyId` inside that ARN is that service's to draw, so it is read off its own
    // report of the policy the create just made rather than taken out of the ARN here.
    if let Some(reported) = read_or_gone(ctx, region, GET_POLICY, &policy_uri(&arn)).await? {
        if let Some(policy_id) = reported_text(&reported, "policyId") {
            attributes.insert(POLICY_ID_ATTRIBUTE.to_string(), policy_id);
        }
    }
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Apply a changed declaration to the automated reasoning policy the stack created, through
/// `UpdateAutomatedReasoningPolicy` — the one call that rewrites a policy that exists.
///
/// That update takes the whole `policyDefinition` and REPLACES it, so a declaration stating
/// none states no update at all and is reported as a change the deployment could not apply
/// rather than as a call that would blank the policy's rules.
async fn update_automated_reasoning_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let mut request = policy_members(declared)?;
    request.remove(KMS_KEY_MEMBER);
    if !request.contains_key(POLICY_DEFINITION_MEMBER) {
        return Ok(None);
    }
    let answered = call_bedrock(
        ctx,
        region,
        UPDATE_POLICY,
        "PATCH",
        &policy_uri(&resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(
        &answered,
        POLICY_ATTRIBUTES,
    ))))
}

/// Cut the immutable version an `AWS::Bedrock::AutomatedReasoningPolicyVersion` declares,
/// through `CreateAutomatedReasoningPolicyVersion` — so a guardrail that names the versioned
/// ARN the stack publishes validates against the snapshot the cut froze rather than against a
/// draft that moves on.
///
/// The identity is Amazon Bedrock's: that create NUMBERS the cut and answers the policy's ARN
/// with that number after it, which is the ARN every read, write and delete of the version
/// takes and so is this resource's physical id.
async fn create_automated_reasoning_policy_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let properties = declared_members(&resource.properties);
    let policy_arn = properties
        .get(POLICY_ARN_PROPERTY)
        .and_then(scalar_text)
        .unwrap_or_default();
    let mut request = Map::new();
    if let Some(hash) = properties.get(LAST_UPDATED_HASH_PROPERTY).and_then(scalar_text) {
        request.insert(LAST_UPDATED_HASH_MEMBER.to_string(), Value::String(hash));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, LOWER_CASED_TAG));
    }
    let answered = call_bedrock(
        ctx,
        region,
        CREATE_POLICY_VERSION,
        "POST",
        &format!(
            "{AUTOMATED_REASONING_POLICIES_URI}/{}/{POLICY_VERSIONS_SEGMENT}",
            percent_encoded(&policy_arn)
        ),
        Some(&Value::Object(request)),
    )
    .await?;
    let mut attributes = reported_attributes(&answered, POLICY_VERSION_ATTRIBUTES);
    let (Some(versioned), Some(version)) = (
        attributes.get(POLICY_ARN_ATTRIBUTE).cloned(),
        attributes.get(VERSION_ATTRIBUTE).cloned(),
    ) else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Bedrock control plane answered a cut automated reasoning \
                      policy version without a versioned ARN and a version"
                .to_string(),
        });
    };
    // The ARN that create answers is the VERSIONED one; the half of this resource's identity
    // that is not the number is the policy itself, which is that ARN without the suffix.
    let policy = versioned
        .strip_suffix(&format!("{POLICY_VERSION_SEPARATOR}{version}"))
        .unwrap_or(&policy_arn)
        .to_string();
    attributes.insert(POLICY_ARN_ATTRIBUTE.to_string(), policy.clone());
    Ok(Created {
        physical_resource_id: Some(bedrock_policy_version_identity(&policy, &version)),
        attributes,
    })
}

/// Create the prompt router an `AWS::Bedrock::IntelligentPromptRouter` declares, through
/// `CreatePromptRouter` — so an invocation addressed to the ARN the stack publishes is really
/// routed between the models the template declared.
///
/// The identity is Amazon Bedrock's: the `promptRouterArn` it minted becomes this resource's
/// physical id, and the status, the kind and the instants it keeps for the router reach the
/// resource off that service's own report of it, never computed here.
async fn create_prompt_router(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = match camel_cased(&resource.properties, 0)? {
        Value::Object(members) => members,
        _ => Map::new(),
    };
    request.remove(TAGS_MEMBER);
    if !request.contains_key(PROMPT_ROUTER_NAME_MEMBER) {
        request.insert(
            PROMPT_ROUTER_NAME_MEMBER.to_string(),
            Value::String(resource.physical_resource_id.clone()),
        );
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, LOWER_CASED_TAG));
    }
    let answered = call_bedrock(
        ctx,
        region,
        CREATE_PROMPT_ROUTER,
        "POST",
        PROMPT_ROUTERS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(arn) = reported_text(&answered, "promptRouterArn") else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Bedrock control plane answered a created prompt router \
                      without an ARN"
                .to_string(),
        });
    };
    let mut attributes =
        match read_or_gone(ctx, region, GET_PROMPT_ROUTER, &prompt_router_uri(&arn)).await? {
            Some(router) => reported_attributes(&router, PROMPT_ROUTER_ATTRIBUTES),
            None => BTreeMap::new(),
        };
    attributes.insert(PROMPT_ROUTER_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The members an automated reasoning policy's create and update take, out of one declared
/// property document: every member name re-cased ([`camel_cased`]), the tags left out — the
/// create adds them, the update does not take them — and the KMS key renamed to the member
/// that call takes it as.
fn policy_members(declared: &Value) -> Result<Map<String, Value>, Refusal> {
    let mut request = match camel_cased(declared, 0)? {
        Value::Object(members) => members,
        // A declaration that is not an object declares no member of the request.
        _ => Map::new(),
    };
    request.remove(TAGS_MEMBER);
    if let Some(key) = request.remove(KMS_KEY_PROPERTY) {
        request.insert(KMS_KEY_MEMBER.to_string(), key);
    }
    Ok(request)
}

/// The resource's declared properties as a member map, or an EMPTY map for a declaration that
/// states none.
fn declared_members(declared: &Value) -> Map<String, Value> {
    declared.as_object().cloned().unwrap_or_else(Map::new)
}

/// One call on Amazon Bedrock's own control plane, NAMED: this signing name is shared by
/// several services of the Bedrock family, and the SDK diagnostic a refused call is reported
/// with is the CALLED service's, which only the operation says
/// ([`crate::state::provisioning::sdk_diagnostics`]).
async fn call_bedrock(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

/// Amazon Bedrock's own read of one resource at `uri`, or `None` where that service holds
/// none (`ResourceNotFoundException`, judged on the CODE).
async fn read_or_gone(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<Option<Value>, Refusal> {
    match call_bedrock(ctx, region, operation, "GET", uri, None).await {
        Ok(answer) => Ok(Some(answer)),
        Err(refusal) if refusal.code == BEDROCK_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The account's installed enforced guardrail configuration, where the one Amazon Bedrock
/// holds is the one this resource installed (`ListEnforcedGuardrailsConfiguration` reports at
/// most one, which is the length its own output member fixes), or `None` where the account
/// holds none or holds another.
async fn installed_enforced_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    config_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answer) = read_or_gone(
        ctx,
        region,
        LIST_ENFORCED_GUARDRAILS_CONFIGURATION,
        ENFORCED_GUARDRAILS_URI,
    )
    .await?
    else {
        return Ok(None);
    };
    let installed = answer
        .get("guardrailsConfig")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|config| reported_text(config, CONFIG_ID_MEMBER).as_deref() == Some(config_id))
        .cloned();
    Ok(installed)
}

/// The URI one guardrail is addressed at: the collection plus the `guardrailIdentifier`
/// `@httpLabel`, escaped as a single path segment ([`percent_encoded`]) so a value carrying
/// URI structure addresses one guardrail rather than another path.
fn guardrail_uri(identifier: &str) -> String {
    format!("{BEDROCK_GUARDRAILS_URI}/{}", percent_encoded(identifier))
}

/// The URI one numbered REVISION of a guardrail is addressed at: the guardrail plus the
/// `guardrailVersion` `@httpQuery` that selects it.
fn guardrail_revision_uri(identifier: &str, version: &str) -> String {
    format!(
        "{}?{GUARDRAIL_VERSION_QUERY}={}",
        guardrail_uri(identifier),
        percent_encoded(version)
    )
}

/// The VERSIONED ARN a cut automated reasoning policy version is addressed by, built from the
/// two parts of this resource's physical id ([`bedrock_policy_version_identity`]); `None` for a
/// physical id that is not such a pair, which addresses no version.
fn versioned_policy_arn(physical_resource_id: &str) -> Option<String> {
    let (policy_arn, version) = bedrock_policy_version_identity_parts(physical_resource_id)?;
    Some(format!("{policy_arn}{POLICY_VERSION_SEPARATOR}{version}"))
}

/// The URI one automated reasoning policy REVISION is addressed at: the collection plus the
/// `policyArn` `@httpLabel`, which carries the `:<version>` suffix when it names a numbered
/// version.
fn policy_uri(policy_arn: &str) -> String {
    format!(
        "{AUTOMATED_REASONING_POLICIES_URI}/{}",
        percent_encoded(policy_arn)
    )
}

/// The URI one prompt router is addressed at: the collection plus the `promptRouterArn`
/// `@httpLabel`.
fn prompt_router_uri(arn: &str) -> String {
    format!("{PROMPT_ROUTERS_URI}/{}", percent_encoded(arn))
}

/// The `@idempotencyToken` the create of one of these resources carries:
/// [`CLIENT_TOKEN_CHARS`] characters derived from the resource's own computed physical id,
/// which is a function of the stack and the resource's logical id — so the same declaration of
/// the same stack asks for the same resource rather than a second one.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every resource type this family owns is a type a template may DECLARE and a type
    /// something PROVISIONS: a registered type the catalogue of recognised types does not
    /// carry would be refused at submit with "Unrecognized resource types", so no stack could
    /// ever reach the arms here, and a recognised type with no provisioner would deploy as
    /// declared-only — a client that deployed it reading nothing back from the control plane
    /// that is supposed to own it.
    #[test]
    fn every_type_of_the_family_is_recognized_and_provisioned() {
        for resource_type in [
            BEDROCK_GUARDRAIL_VERSION,
            BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
            BEDROCK_RESOURCE_POLICY,
            BEDROCK_AUTOMATED_REASONING_POLICY,
            BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
            BEDROCK_INTELLIGENT_PROMPT_ROUTER,
        ] {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
            assert!(
                control_plane_resource_of(resource_type).is_some(),
                "case {resource_type:?}: expected the family to own it, it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// And a type of another family is none of them, so the dispatcher claims nothing it does
    /// not own.
    #[test]
    fn a_type_of_another_family_is_not_one_of_these() {
        for resource_type in [
            crate::state::template::BEDROCK_GUARDRAIL,
            crate::state::template::BEDROCK_SESSION,
            "AWS::Bedrock::NotAThing",
        ] {
            assert!(
                control_plane_resource_of(resource_type).is_none(),
                "case {resource_type:?}: expected the family not to own it, it does"
            );
        }
    }
}
