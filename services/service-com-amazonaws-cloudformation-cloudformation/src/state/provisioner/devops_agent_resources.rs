// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon Web Services DevOps Agent CONTROL plane: the
//! agent space an `AWS::DevOpsAgent::AgentSpace` declares, the service association an
//! `AWS::DevOpsAgent::Association` declares inside one, and the private connection an
//! `AWS::DevOpsAgent::PrivateConnection` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! Each resource is created in that service itself, so a client's own `GetAgentSpace`,
//! `ListAgentSpaces`, `GetAssociation`, `ListAssociations`, `DescribePrivateConnection` and
//! `ListPrivateConnections` resolve the identities the stack publishes, and the tag plane of
//! that service answers for the ARNs it publishes.
//!
//! Two of the three identities are that service's to MINT. `CreateAgentSpace` takes the space's
//! NAME and answers the `agentSpaceId` it drew, and `AssociateService` takes the space and the
//! service id and answers the `associationId` it drew, so neither identity is a name
//! CloudFormation decides ([`super::template::identity_is_service_assigned`] names both types).
//! A PRIVATE CONNECTION is the other case: `CreatePrivateConnection` takes the `name` the
//! declaration states ("Unique name for this Private Connection within the account") and every
//! later call addresses the connection by it, so the identity is the one the naming rules
//! compute from the declaration's own `Name`.
//!
//! An agent space and an association are usable as soon as their creates answer — that service
//! reports neither in a transient status, and an association is stored only once every role its
//! configuration names has been resolved. A PRIVATE CONNECTION is not: "The creation is
//! asynchronous and returns CREATE_IN_PROGRESS status", so its creation is held open until that
//! service reports it `ACTIVE` ([`devops_agent_private_connection_readiness`]) and its deletion
//! until that service no longer holds it ([`devops_agent_private_connection_removal`]), the
//! delete answering `DELETE_IN_PROGRESS`.
//!
//! An association whose configuration names a role that service will not assume is that
//! service's own refusal, which fails the resource and rolls the stack back with that refusal
//! as the reason, rather than being decided here.

use super::*;

/// The DevOps Agent control plane's signing name, from its model (`sigv4Name: aidevops`, which
/// is also its `awsService.arnNamespace` and its `endpointPrefix`). It speaks `restJson1`, so
/// its calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http`
/// binding declares, naming the operation so a refusal is reported the way that service's own
/// SDK raises it.
pub(in crate::state) const DEVOPSAGENT_SIGNING_NAME: &str = "aidevops";

/// That service's ARN namespace, which an agent space's and a private connection's ARN are
/// named under.
pub(in crate::state) const DEVOPSAGENT_ARN_NAMESPACE: &str = "aidevops";

/// The `AWS::<Namespace>::<Resource>` type of a DevOps Agent AGENT SPACE: the control-plane
/// resource `CreateAgentSpace` mints, which every resource of that service lives inside.
///
/// `Ref` returns the `agentSpaceId` that service assigned — the type's primary identifier and
/// the handle every agent-space API takes — and `Fn::GetAtt` reads that id, the space's ARN and
/// the two instants of that service's clock ([`DEVOPSAGENT_AGENT_SPACE_ATTRIBUTES`]).
pub(in crate::state) const DEVOPSAGENT_AGENT_SPACE: &str = "AWS::DevOpsAgent::AgentSpace";

/// The `AWS::<Namespace>::<Resource>` type of a DevOps Agent SERVICE ASSOCIATION: the
/// association inside one agent space that "defin[es] how the agent interacts with external
/// services", which that service's own `AssociateService` makes.
///
/// The association is a BINDING — of one service to one agent space — so what identifies it is
/// the pair every call of that service on one takes, the agent space and the `associationId` it
/// minted ([`super::template::composite_identity_properties`]); `Fn::GetAtt` reads that id, the
/// space holding it, the validation status that service reports it in and the two instants of
/// its clock.
pub(in crate::state) const DEVOPSAGENT_ASSOCIATION: &str = "AWS::DevOpsAgent::Association";

/// The `AWS::<Namespace>::<Resource>` type of a DevOps Agent PRIVATE CONNECTION: the
/// connection to a target resource that `CreatePrivateConnection` makes, service-managed or
/// self-managed by the mode the declaration states.
///
/// `Ref` returns the connection's NAME — the identity every call of that service on one is
/// addressed by — and `Fn::GetAtt` reads its ARN, the type the mode put it in and the status
/// that service reports it in ([`DEVOPSAGENT_PRIVATE_CONNECTION_ATTRIBUTES`]).
pub(in crate::state) const DEVOPSAGENT_PRIVATE_CONNECTION: &str =
    "AWS::DevOpsAgent::PrivateConnection";

/// The resource path an agent space's ARN carries before the identifier that service minted,
/// and the one a private connection's carries before its name — both read off that service's
/// own `resourceArn` pattern, which admits `agentspace/<id>`, `service/<id>` and
/// `private-connection/<name>` and nothing else.
pub(in crate::state) const DEVOPSAGENT_AGENT_SPACE_PATH: &str = "agentspace";
pub(in crate::state) const DEVOPSAGENT_PRIVATE_CONNECTION_PATH: &str = "private-connection";

/// The attributes an `AWS::DevOpsAgent::AgentSpace` publishes: the id that service minted, the
/// ARN built around it, and the two instants of that service's clock — every value that control
/// plane DECIDES about a space rather than taking from the declaration.
///
/// Only the id and the ARN are values a naming rule can compute a stand-in for; the instants
/// reach the resource off that service's own report of the space.
pub(in crate::state) const DEVOPSAGENT_AGENT_SPACE_ATTRIBUTES: &[&str] = &[
    DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE,
    DEVOPSAGENT_ARN_ATTRIBUTE,
    DEVOPSAGENT_CREATED_AT_ATTRIBUTE,
    DEVOPSAGENT_UPDATED_AT_ATTRIBUTE,
];

/// The attributes an `AWS::DevOpsAgent::Association` publishes, read the same way: the id that
/// service minted, the space holding the association, the validation status it reports and the
/// two instants of its clock.
pub(in crate::state) const DEVOPSAGENT_ASSOCIATION_ATTRIBUTES: &[&str] = &[
    DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE,
    DEVOPSAGENT_ASSOCIATION_ID_ATTRIBUTE,
    DEVOPSAGENT_CREATED_AT_ATTRIBUTE,
    DEVOPSAGENT_STATUS_ATTRIBUTE,
    DEVOPSAGENT_UPDATED_AT_ATTRIBUTE,
];

/// The attributes an `AWS::DevOpsAgent::PrivateConnection` publishes: the ARN built around the
/// declared name, the type the mode put the connection in, and the status that service reports
/// its asynchronous creation at.
pub(in crate::state) const DEVOPSAGENT_PRIVATE_CONNECTION_ATTRIBUTES: &[&str] = &[
    DEVOPSAGENT_ARN_ATTRIBUTE,
    DEVOPSAGENT_STATUS_ATTRIBUTE,
    DEVOPSAGENT_TYPE_ATTRIBUTE,
];

/// The attribute names the three types publish, each spelled as the member that service reports
/// the value in with an upper-cased initial.
pub(in crate::state) const DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE: &str = "AgentSpaceId";
pub(in crate::state) const DEVOPSAGENT_ASSOCIATION_ID_ATTRIBUTE: &str = "AssociationId";
pub(in crate::state) const DEVOPSAGENT_ARN_ATTRIBUTE: &str = "Arn";
pub(in crate::state) const DEVOPSAGENT_STATUS_ATTRIBUTE: &str = "Status";
pub(in crate::state) const DEVOPSAGENT_TYPE_ATTRIBUTE: &str = "Type";
pub(in crate::state) const DEVOPSAGENT_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
pub(in crate::state) const DEVOPSAGENT_UPDATED_AT_ATTRIBUTE: &str = "UpdatedAt";

/// The properties the ASSOCIATION's composite identity is made of: the agent space the
/// association is in and the id that service minted for it, which is the pair every call of
/// that service on one is addressed by (`GetAssociation` and `DisassociateService` each bind
/// both as the labels of `/v1/agentspaces/{agentSpaceId}/associations/{associationId}`).
pub(in crate::state) const DEVOPSAGENT_ASSOCIATION_IDENTITY: &[&str] =
    &["AgentSpaceId", "AssociationId"];

/// The collections that service binds its resources to, as its own `@http` traits declare:
/// `POST /v1/agentspaces` creates a space and `GET`/`DELETE /v1/agentspaces/{agentSpaceId}`
/// read and remove one; `POST /v1/agentspaces/{agentSpaceId}/associations` creates an
/// association, `…/associations/validate` validates the AWS ones and
/// `GET`/`DELETE …/associations/{associationId}` read and remove one;
/// `POST /v1/private-connections` creates a connection and
/// `GET`/`DELETE /v1/private-connections/{name}` read and remove one.
const AGENT_SPACES_URI: &str = "/v1/agentspaces";
const ASSOCIATIONS_SEGMENT: &str = "associations";
const VALIDATE_SEGMENT: &str = "validate";
const PRIVATE_CONNECTIONS_URI: &str = "/v1/private-connections";

/// The operations this module calls, as that service's own model names them.
const CREATE_AGENT_SPACE: &str = "CreateAgentSpace";
const GET_AGENT_SPACE: &str = "GetAgentSpace";
const DELETE_AGENT_SPACE: &str = "DeleteAgentSpace";
const ASSOCIATE_SERVICE: &str = "AssociateService";
const VALIDATE_AWS_ASSOCIATIONS: &str = "ValidateAwsAssociations";
const GET_ASSOCIATION: &str = "GetAssociation";
const DISASSOCIATE_SERVICE: &str = "DisassociateService";
const CREATE_PRIVATE_CONNECTION: &str = "CreatePrivateConnection";
const DESCRIBE_PRIVATE_CONNECTION: &str = "DescribePrivateConnection";
const DELETE_PRIVATE_CONNECTION: &str = "DeletePrivateConnection";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its reads and its deletes), and the one it
/// answers for an agent space the caller cannot reach (`AccessDeniedException`, HTTP 403, how
/// every operation addressed INSIDE a space answers for a space that resolves to none).
///
/// Both are judged on the CODE and never on a message that carries the request's own values. A
/// delete of a resource inside a space the space's own delete already took away answers the
/// second of them, so a teardown reads it as the resource being gone exactly as it reads the
/// first.
const DEVOPSAGENT_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const DEVOPSAGENT_ACCESS_DENIED: &str = "AccessDeniedException";

/// That service's own error code for a refusal of the request's values
/// (`ValidationException`, HTTP 400) — the code it answers a configuration naming a role it
/// could not assume under, which the association's provider reports under its own
/// `HandlerErrorCode` class ([`Provisioner::handler_error_class`]).
pub(in crate::state) const DEVOPSAGENT_VALIDATION_EXCEPTION: &str = "ValidationException";

/// The members the creates answer and the reads report, as that service's model spells them.
const AGENT_SPACE_MEMBER: &str = "agentSpace";
const AGENT_SPACE_ID_MEMBER: &str = "agentSpaceId";
const ASSOCIATION_MEMBER: &str = "association";
const ASSOCIATION_ID_MEMBER: &str = "associationId";
const NAME_MEMBER: &str = "name";
const TYPE_MEMBER: &str = "type";
const STATUS_MEMBER: &str = "status";
const CREATED_AT_MEMBER: &str = "createdAt";
const UPDATED_AT_MEMBER: &str = "updatedAt";

/// The member both taggable creates take their tag set as: a `Tags` MAP, so the set travels as
/// the map of key to value that member takes ([`tags_as_map`]) rather than as a list of pairs.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` `CreateAgentSpace` carries, and how many characters the one this
/// provisioner sends holds.
///
/// It is DERIVED from the resource's own computed physical id — a function of the stack and the
/// resource's logical id — so a create retried for the same declaration asks for the space the
/// first call made rather than a second one. Derived rather than sent as that id: the member is
/// `@length(max: 64)` over `^[!-~]+$`.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 40;

/// The `ValidationStatus` an association this service could not validate is reported in: the
/// value of that enum for an association that "has failed validation and requires attention".
/// Nothing a wait does brings an association out of it, so it fails the resource.
const ASSOCIATION_INVALID: &str = "invalid";

/// The `PrivateConnectionStatus` a connection that is up is reported in — the status its
/// asynchronous creation settles at, and the one in which it serves.
const PRIVATE_CONNECTION_ACTIVE: &str = "ACTIVE";

/// The `PrivateConnectionStatus` a connection is still SETTLING in: a created one is
/// `CREATE_IN_PROGRESS`, in which the connection does not serve yet. `DELETE_IN_PROGRESS` is
/// not one: a teardown is what [`devops_agent_private_connection_removal`] waits on.
const PRIVATE_CONNECTION_SETTLING: &[&str] = &["CREATE_IN_PROGRESS"];

/// Every property of `AWS::DevOpsAgent::AgentSpace` this arm carries onto the owning API, so a
/// declaration stating one outside the set is REFUSED rather than reported as created without
/// it ([`refuse_unmapped_properties`]).
const AGENT_SPACE_MAPPED_PROPERTIES: &[&str] =
    &["Description", "KmsKeyArn", "Locale", "Name", "Tags"];

/// The properties of that type and the member of `CreateAgentSpace` each is carried as: every
/// one is the member of the same name with a lower-cased initial ([`lower_camel_members`]),
/// which is what makes the declaration the request.
const AGENT_SPACE_MEMBERS: &[(&str, &str)] = &[
    ("Description", "description"),
    ("KmsKeyArn", "kmsKeyArn"),
    ("Locale", "locale"),
    ("Name", "name"),
];

/// Every property of `AWS::DevOpsAgent::Association` this arm carries onto the owning API.
const ASSOCIATION_MAPPED_PROPERTIES: &[&str] = &[
    "AgentSpaceId",
    "Capabilities",
    "Configuration",
    "NotificationPolicy",
    "ServiceId",
];

/// The properties of that type and the member of `AssociateService` each is carried as, read
/// the same way the space's are. `AgentSpaceId` is NOT among them: it is the `@httpLabel` the
/// association's collection is addressed under rather than a member of the document.
const ASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    ("Capabilities", "capabilities"),
    ("Configuration", "configuration"),
    ("NotificationPolicy", "notificationPolicy"),
    ("ServiceId", "serviceId"),
];

/// The property an association names the agent space it belongs to by.
const ASSOCIATION_AGENT_SPACE_PROPERTY: &str = "AgentSpaceId";

/// Every property of `AWS::DevOpsAgent::PrivateConnection` this arm carries onto the owning
/// API.
const PRIVATE_CONNECTION_MAPPED_PROPERTIES: &[&str] = &["ConnectionConfiguration", "Name", "Tags"];

/// The property a private connection states its MODE in, and the member `CreatePrivateConnection`
/// takes that mode as: the declaration's `ConnectionConfiguration` IS the `mode` union, whose
/// two members are the two kinds of connection ([`devops_agent_modelled`] says which of its
/// values are not text).
const PRIVATE_CONNECTION_MODE_PROPERTY: &str = "ConnectionConfiguration";
const PRIVATE_CONNECTION_MODE_MEMBER: &str = "mode";

/// Create the agent space an `AWS::DevOpsAgent::AgentSpace` declares, in the DevOps Agent
/// control plane — so a client that deployed the stack reads it back through that service's own
/// `GetAgentSpace` and `ListAgentSpaces` for the id the stack published, and the name,
/// description, locale and encryption key the declaration asked for are really in force.
///
/// The declared properties ARE the create's members once their initials are lower-cased
/// ([`AGENT_SPACE_MEMBERS`]), with the declared tags beside the ones CloudFormation gives the
/// resource ([`tags_of`]) as the `Tags` map that call's own `tags` member takes.
///
/// The identity is that service's: the `agentSpaceId` it answered becomes this resource's
/// physical id — the type's primary identifier, which its `Ref` returns — and the ARN built
/// around it and the two instants are read off that service's own answer rather than recomputed
/// here.
pub(super) async fn create_devops_agent_space(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, AGENT_SPACE_MAPPED_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    for (property, member) in AGENT_SPACE_MEMBERS {
        if let Some(declared) = properties.get(*property) {
            request.insert((*member).to_string(), declared_member(member, declared)?);
        }
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        CREATE_AGENT_SPACE,
        "POST",
        AGENT_SPACES_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let space = answered
        .get(AGENT_SPACE_MEMBER)
        .cloned()
        .unwrap_or(Value::Null);
    let agent_space_id =
        answered_identifier(&space, AGENT_SPACE_ID_MEMBER, CREATE_AGENT_SPACE)?;
    Ok(Created {
        attributes: reported_agent_space_attributes(region, &space),
        physical_resource_id: Some(agent_space_id),
    })
}

/// Create the service association an `AWS::DevOpsAgent::Association` declares, in the agent
/// space its `AgentSpaceId` names — so a client that deployed the stack reads it back through
/// that service's own `GetAssociation` and `ListAssociations` for the identity the stack
/// published.
///
/// The declared properties are the create's members the same way, with the agent space taken
/// out of the document: it is the `@httpLabel` the association's collection is addressed under,
/// stated by a template as a reference to the space of the same stack, so what reaches it is
/// the id that service minted.
///
/// Every role the declared configuration names is resolved by that service BEFORE it stores the
/// association, so a configuration naming one it could not assume is its own refusal and fails
/// this resource with that refusal as the reason. Once the association is written, the AWS
/// associations of the space are VALIDATED through that service's own
/// `ValidateAwsAssociations`, which is what sets each one's status, and the association is read
/// back for the values the create cannot report.
pub(super) async fn create_devops_agent_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ASSOCIATION_MAPPED_PROPERTIES)?;
    let properties = declared_properties(resource);
    let agent_space_id = properties
        .get(ASSOCIATION_AGENT_SPACE_PROPERTY)
        .map(attribute_text)
        .unwrap_or_default();
    let mut request = Map::new();
    for (property, member) in ASSOCIATION_MEMBERS {
        if let Some(declared) = properties.get(*property) {
            request.insert((*member).to_string(), declared_member(member, declared)?);
        }
    }
    let answered = call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        ASSOCIATE_SERVICE,
        "POST",
        &associations_uri(&agent_space_id),
        Some(&Value::Object(request)),
    )
    .await?;
    let association = answered
        .get(ASSOCIATION_MEMBER)
        .cloned()
        .unwrap_or(Value::Null);
    let association_id =
        answered_identifier(&association, ASSOCIATION_ID_MEMBER, ASSOCIATE_SERVICE)?;
    call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        VALIDATE_AWS_ASSOCIATIONS,
        "POST",
        &validate_associations_uri(&agent_space_id),
        None,
    )
    .await?;
    let physical_resource_id = association_identity(&agent_space_id, &association_id);
    Ok(Created {
        attributes: devops_agent_association_attributes(ctx, region, &physical_resource_id).await?,
        physical_resource_id: Some(physical_resource_id),
    })
}

/// Create the private connection an `AWS::DevOpsAgent::PrivateConnection` declares, under the
/// name CloudFormation decided — this resource's physical id, which is what the type's `Ref`
/// returns and the handle every call of that service on a connection takes.
///
/// The declaration's `ConnectionConfiguration` IS the `mode` the create takes, once its members'
/// initials are lower-cased: a `ServiceManaged` configuration names the host, the VPC, the
/// subnets, the security groups and the port ranges the service-managed Resource Gateway is
/// built for, and a `SelfManaged` one names the resource configuration the caller already made.
///
/// The creation is asynchronous, so what this answers is the connection `CREATE_IN_PROGRESS`
/// and the resource is held open until that service reports it `ACTIVE`
/// ([`devops_agent_private_connection_readiness`]).
pub(super) async fn create_devops_agent_private_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PRIVATE_CONNECTION_MAPPED_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(declared) = properties.get(PRIVATE_CONNECTION_MODE_PROPERTY) {
        request.insert(
            PRIVATE_CONNECTION_MODE_MEMBER.to_string(),
            declared_member(PRIVATE_CONNECTION_MODE_MEMBER, declared)?,
        );
    }
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        CREATE_PRIVATE_CONNECTION,
        "POST",
        PRIVATE_CONNECTIONS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::attributes(reported_connection_attributes(
        region,
        &resource.physical_resource_id,
        &answered,
    )))
}

/// Whether that service has finished bringing up the private connection a stack created.
///
/// A created connection is `CREATE_IN_PROGRESS` — "The creation is asynchronous and returns
/// CREATE_IN_PROGRESS status" — so the resource's creation is finished once that service reports
/// it `ACTIVE`. Any other status is one no wait will bring a connection out of (one whose
/// create failed, one being torn down), and a connection that service no longer holds is in the
/// same position, nothing being left to create it.
pub(super) async fn devops_agent_private_connection_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(connection) = read_private_connection(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "the DevOps Agent control plane holds no private connection {physical_resource_id}"
        )));
    };
    let status = reported_text(&connection, STATUS_MEMBER).unwrap_or_default();
    if status == PRIVATE_CONNECTION_ACTIVE {
        return Ok(Readiness::Ready);
    }
    if PRIVATE_CONNECTION_SETTLING.contains(&status.as_str()) {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "the DevOps Agent control plane reports private connection {physical_resource_id} as \
         {status}"
    )))
}

/// Whether that service reports the association a stack created as one it validated.
///
/// `AssociateService` resolves every role the configuration names before it stores the
/// association, and `ValidateAwsAssociations` sets the status from the trust in force, so an
/// association that service reports `invalid` is one nothing is going to bring up — its
/// configuration names a role that service will not assume — and the resource fails rather than
/// waiting a window out. An association it no longer holds is in the same position.
pub(super) async fn devops_agent_association_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(association) = read_association(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "the DevOps Agent control plane holds no association {physical_resource_id}"
        )));
    };
    let status = reported_text(&association, STATUS_MEMBER).unwrap_or_default();
    if status == ASSOCIATION_INVALID {
        return Ok(Readiness::Failed(format!(
            "the DevOps Agent control plane reports association {physical_resource_id} as \
             {status}"
        )));
    }
    Ok(Readiness::Ready)
}

/// The attributes that service publishes for a private connection it now reports up: its own
/// read of the connection, read the one way [`reported_connection_attributes`] reads one.
///
/// The status is what the create cannot report — a connection the create has just answered for
/// is `CREATE_IN_PROGRESS` — so the type's attributes are read off the connection again once
/// that service reports it `ACTIVE`.
pub(super) async fn devops_agent_private_connection_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_private_connection(ctx, region, physical_resource_id)
            .await?
            .as_ref()
            .map(|connection| {
                reported_connection_attributes(region, physical_resource_id, connection)
            })
            .unwrap_or_default(),
    )
}

/// The attributes that service publishes for one association: its own read of it, which carries
/// the status and the instants the create's answer cannot.
pub(super) async fn devops_agent_association_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(read_association(ctx, region, physical_resource_id)
        .await?
        .as_ref()
        .map(reported_association_attributes)
        .unwrap_or_default())
}

/// The attributes that service publishes for one agent space, read off its own report of it.
pub(super) async fn devops_agent_space_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(read_agent_space(ctx, region, physical_resource_id)
        .await?
        .as_ref()
        .map(|space| reported_agent_space_attributes(region, space))
        .unwrap_or_default())
}

/// Delete the agent space a stack created, by the `agentSpaceId` it was created under — this
/// resource's physical id, which is what `Ref` returns for the type. One that service no longer
/// holds (its modelled 404) is already in the state the delete asks for.
pub(super) async fn delete_devops_agent_space(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    devops_agent_delete(
        ctx,
        region,
        DELETE_AGENT_SPACE,
        &agent_space_uri(physical_resource_id),
    )
    .await
}

/// Remove the association a stack created, by the agent space and the association its physical
/// id names — the two identifiers that call is addressed by. A space that service no longer
/// holds answers its own `AccessDeniedException` for anything inside it, which is the
/// association being gone with the space that held it.
pub(super) async fn delete_devops_agent_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    devops_agent_delete(
        ctx,
        region,
        DISASSOCIATE_SERVICE,
        &association_uri(physical_resource_id),
    )
    .await
}

/// Delete the private connection a stack created, by the name it was created under.
pub(super) async fn delete_devops_agent_private_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    devops_agent_delete(
        ctx,
        region,
        DELETE_PRIVATE_CONNECTION,
        &private_connection_uri(physical_resource_id),
    )
    .await
}

/// Whether that service has finished removing the private connection a stack deleted.
///
/// `DeletePrivateConnection` answers the connection `DELETE_IN_PROGRESS` — "The deletion is
/// asynchronous and returns DELETE_IN_PROGRESS status" — so it is still there when the delete
/// answers and the deletion is finished once that service no longer holds it. Which is what
/// keeps a stack from reporting a connection deleted while a client reading the name it
/// published still gets a live record.
pub(super) async fn devops_agent_private_connection_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    match read_private_connection(ctx, region, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(connection) => Ok(Removal::Pending(
            reported_text(&connection, STATUS_MEMBER).unwrap_or_default(),
        )),
    }
}

/// The agent space's configuration as that service reports it, for drift detection:
/// `GetAgentSpace`'s own record, read by the id the stack published. One it no longer holds was
/// deleted.
pub(super) async fn describe_devops_agent_space(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_agent_space(ctx, region, physical_resource_id)
        .await?
        .map(|space| {
            reported_as_properties(
                &space,
                &[
                    ("Name", NAME_MEMBER),
                    ("Description", "description"),
                    ("Locale", "locale"),
                    ("KmsKeyArn", "kmsKeyArn"),
                ],
            )
        }))
}

/// The association's configuration as that service reports it, for drift detection:
/// `GetAssociation`'s own record, read by the pair the stack published.
pub(super) async fn describe_devops_agent_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_association(ctx, region, physical_resource_id)
        .await?
        .map(|association| {
            reported_as_properties(
                &association,
                &[
                    ("ServiceId", "serviceId"),
                    ("AgentSpaceId", AGENT_SPACE_ID_MEMBER),
                ],
            )
        }))
}

/// The private connection's configuration as that service reports it, for drift detection:
/// `DescribePrivateConnection`'s own record, read by the name the stack published.
pub(super) async fn describe_devops_agent_private_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_private_connection(ctx, region, physical_resource_id)
            .await?
            .map(|connection| reported_as_properties(&connection, &[("Name", NAME_MEMBER)])),
    )
}

/// How the `AWS::DevOpsAgent::Association` provider words a refusal of the call it made: the
/// OPERATION it was carrying out failed, with the TYPE it manages and the exception its SDK
/// raised quoted inside the sentence ([`Provisioner::handler_message`] says where the wording
/// is recorded).
pub(in crate::state) fn devops_agent_operation_failure(
    resource_type: &str,
    message: &str,
) -> String {
    format!("Error occurred during operation '{resource_type}: {message}'.")
}

/// The ARN of one agent space, as that service reports and accepts it
/// (`:aidevops:<region>:<account>:agentspace/<agentSpaceId>`).
pub(in crate::state) fn devops_agent_space_arn(region: &str, agent_space_id: &str) -> String {
    ::emulator_server::emulator_arn(
        DEVOPSAGENT_ARN_NAMESPACE,
        region,
        &format!("{DEVOPSAGENT_AGENT_SPACE_PATH}/{agent_space_id}"),
    )
}

/// The ARN of one private connection, read the same way
/// (`:aidevops:<region>:<account>:private-connection/<name>`).
pub(in crate::state) fn devops_agent_private_connection_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        DEVOPSAGENT_ARN_NAMESPACE,
        region,
        &format!("{DEVOPSAGENT_PRIVATE_CONNECTION_PATH}/{name}"),
    )
}

/// The physical resource id of one association: the agent space and the association that
/// service minted, joined the way CloudFormation joins the parts of a composite identity.
pub(in crate::state) fn association_identity(agent_space_id: &str, association_id: &str) -> String {
    format!(
        "{agent_space_id}{}{association_id}",
        crate::state::template::COMPOSITE_IDENTITY_SEPARATOR
    )
}

/// The agent space and the association one such identity names. An identifier carrying no
/// separator names no pair, so the whole of it is read as the association and the space is
/// empty — which is what that service's own refusal of the call then judges.
fn association_parts(physical_resource_id: &str) -> (&str, &str) {
    physical_resource_id
        .split_once(crate::state::template::COMPOSITE_IDENTITY_SEPARATOR)
        .unwrap_or(("", physical_resource_id))
}

/// The attributes one reported agent space gives the resource: the id that service minted, the
/// ARN built around it, and the two instants of that service's clock.
fn reported_agent_space_attributes(region: &str, space: &Value) -> BTreeMap<String, String> {
    let agent_space_id = reported_text(space, AGENT_SPACE_ID_MEMBER).unwrap_or_default();
    let mut attributes = reported_instants(space);
    attributes.insert(
        DEVOPSAGENT_ARN_ATTRIBUTE.to_string(),
        devops_agent_space_arn(region, &agent_space_id),
    );
    attributes.insert(
        DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE.to_string(),
        agent_space_id,
    );
    attributes
}

/// The attributes one reported association gives the resource, read the same way.
fn reported_association_attributes(association: &Value) -> BTreeMap<String, String> {
    let mut attributes = reported_instants(association);
    for (attribute, member) in [
        (DEVOPSAGENT_ASSOCIATION_ID_ATTRIBUTE, ASSOCIATION_ID_MEMBER),
        (DEVOPSAGENT_AGENT_SPACE_ID_ATTRIBUTE, AGENT_SPACE_ID_MEMBER),
        (DEVOPSAGENT_STATUS_ATTRIBUTE, STATUS_MEMBER),
    ] {
        attributes.insert(
            attribute.to_string(),
            reported_text(association, member).unwrap_or_default(),
        );
    }
    attributes
}

/// The attributes one reported private connection gives the resource: the ARN built around the
/// name it was created under, the type the mode put it in and the status that service reports
/// it in.
fn reported_connection_attributes(
    region: &str,
    name: &str,
    connection: &Value,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(
        DEVOPSAGENT_ARN_ATTRIBUTE.to_string(),
        devops_agent_private_connection_arn(region, name),
    );
    for (attribute, member) in [
        (DEVOPSAGENT_TYPE_ATTRIBUTE, TYPE_MEMBER),
        (DEVOPSAGENT_STATUS_ATTRIBUTE, STATUS_MEMBER),
    ] {
        attributes.insert(
            attribute.to_string(),
            reported_text(connection, member).unwrap_or_default(),
        );
    }
    attributes
}

/// The two instants of that service's clock a reported resource carries, rendered the one way
/// this crate renders a reported instant ([`instant_text`]): a CloudFormation attribute is text
/// and a timestamp is a value on the wire.
fn reported_instants(reported: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member) in [
        (DEVOPSAGENT_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
        (DEVOPSAGENT_UPDATED_AT_ATTRIBUTE, UPDATED_AT_MEMBER),
    ] {
        attributes.insert(
            attribute.to_string(),
            reported
                .get(member)
                .and_then(instant_text)
                .unwrap_or_default(),
        );
    }
    attributes
}

/// The agent space that service holds under `physical_resource_id`, or `None` when it holds
/// none. The space is reported under the `agentSpace` member of that read's answer.
async fn read_agent_space(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_devops_agent_record(
        ctx,
        region,
        GET_AGENT_SPACE,
        &agent_space_uri(physical_resource_id),
    )
    .await?
    .and_then(|answered| answered.get(AGENT_SPACE_MEMBER).cloned()))
}

/// The association that service holds under `physical_resource_id`, or `None` when it holds
/// none.
async fn read_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_devops_agent_record(
        ctx,
        region,
        GET_ASSOCIATION,
        &association_uri(physical_resource_id),
    )
    .await?
    .and_then(|answered| answered.get(ASSOCIATION_MEMBER).cloned()))
}

/// The private connection that service holds under `physical_resource_id`, or `None` when it
/// holds none. That read reports the connection's own members at the top level of its answer.
async fn read_private_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    read_devops_agent_record(
        ctx,
        region,
        DESCRIBE_PRIVATE_CONNECTION,
        &private_connection_uri(physical_resource_id),
    )
    .await
}

/// The ONE read every resource's read is: that service's own `GET` of the resource, with the
/// not-found it models — and the access refusal it answers for a resource inside an agent space
/// it no longer holds — read as the resource being gone rather than as a refused read.
async fn read_devops_agent_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        operation,
        "GET",
        uri,
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if is_devops_agent_absence(&refusal) => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The ONE delete every resource's delete is: that service's own `DELETE`, with a resource it
/// no longer holds already in the state the delete asks for.
async fn devops_agent_delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        DEVOPSAGENT_SIGNING_NAME,
        region,
        operation,
        "DELETE",
        uri,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if is_devops_agent_absence(&refusal) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether a refusal says the resource is not there: that service's modelled 404, or the access
/// refusal every operation addressed INSIDE an agent space answers for a space that resolves to
/// none — which, for a resource the stack is tearing down, is the space that held it already
/// being gone.
fn is_devops_agent_absence(refusal: &Refusal) -> bool {
    refusal.code == DEVOPSAGENT_RESOURCE_NOT_FOUND || refusal.code == DEVOPSAGENT_ACCESS_DENIED
}

/// One agent space's URI, addressed by the `agentSpaceId` that service minted.
fn agent_space_uri(agent_space_id: &str) -> String {
    format!("{AGENT_SPACES_URI}/{agent_space_id}")
}

/// The associations collection of one agent space, which an association's create is bound to.
fn associations_uri(agent_space_id: &str) -> String {
    format!("{}/{ASSOCIATIONS_SEGMENT}", agent_space_uri(agent_space_id))
}

/// The route that validates the AWS associations of one agent space.
fn validate_associations_uri(agent_space_id: &str) -> String {
    format!("{}/{VALIDATE_SEGMENT}", associations_uri(agent_space_id))
}

/// One association's URI, addressed by the agent space and the association its physical id
/// names.
fn association_uri(physical_resource_id: &str) -> String {
    let (agent_space_id, association_id) = association_parts(physical_resource_id);
    format!("{}/{association_id}", associations_uri(agent_space_id))
}

/// One private connection's URI, addressed by the name it was created under.
fn private_connection_uri(name: &str) -> String {
    format!("{PRIVATE_CONNECTIONS_URI}/{name}")
}

/// The resource's declared properties as the object they are, and the empty object for a
/// declaration that states none.
fn declared_properties(resource: &StoredResource) -> Map<String, Value> {
    resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
}

/// One declared property as the member it travels as: the structure re-cased member by member
/// ([`lower_camel_members`]), with each value then read as the type that member is modelled as
/// ([`modelled_declaration`]).
fn declared_member(member: &str, declared: &Value) -> Result<Value, Refusal> {
    let recased = lower_camel_members(declared, 0)?;
    Ok(modelled_declaration(member, &recased, &devops_agent_modelled))
}

/// What the DevOps Agent control plane models one member as, where that is not TEXT: how many
/// IPv4 addresses each ENI of a service-managed Resource Gateway carries is the one integer any
/// property of the three types reaches (`ServiceManagedInput$ipv4AddressesPerEni`), and whether
/// a capability is enabled the one boolean (`CapabilityConfiguration$enabled`).
fn devops_agent_modelled(member: &str) -> ModelledScalar {
    match member {
        "ipv4AddressesPerEni" => ModelledScalar::Number,
        "enabled" => ModelledScalar::Boolean,
        _ => ModelledScalar::AsWritten,
    }
}

/// The tag set a create carries, where the resource carries tags at all: the declaration's own
/// beside the ones CloudFormation gives the resource, as the MAP that member takes.
fn insert_tags(
    request: &mut Map<String, Value>,
    resource: &StoredResource,
    propagated: &[(String, String)],
) {
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
}

/// The `@idempotencyToken` a create of an agent space carries: [`CLIENT_TOKEN_CHARS`]
/// characters derived from the resource's own computed physical id.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// The identifier a create answered, or the refusal for an answer that carried none: there
/// would be no handle a client could call that service with, and nothing for the stack to
/// publish, so that is a failed create rather than a created resource.
fn answered_identifier(
    answered: &Value,
    member: &str,
    operation: &str,
) -> Result<String, Refusal> {
    match reported_text(answered, member) {
        Some(identifier) => Ok(identifier),
        None => Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{operation} answered no {member}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pair a call on one association is addressed by, read off the composite physical id
    /// the create builds: an identifier carrying the separator names both, and one carrying
    /// none names only the association.
    #[test]
    fn an_association_identity_is_read_down_to_the_pair_a_call_is_addressed_by() {
        let cases: &[(&str, (&str, &str))] = &[
            (
                "11111111-2222-3333-4444-555555555555|aaaa-bbbb",
                ("11111111-2222-3333-4444-555555555555", "aaaa-bbbb"),
            ),
            ("aaaa-bbbb", ("", "aaaa-bbbb")),
        ];
        for (identifier, expected) in cases {
            let read = association_parts(identifier);
            assert_eq!(
                read, *expected,
                "case {identifier:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// A declared property reaches the member it travels as re-cased member by member, with the
    /// one integer and the one boolean of the three types read as the types those members take
    /// however the template spelled them.
    #[test]
    fn a_declared_property_is_the_member_it_travels_as() {
        let cases: &[(&str, Value, Value)] = &[
            (
                PRIVATE_CONNECTION_MODE_MEMBER,
                ::serde_json::json!({"ServiceManaged": {
                    "HostAddress": "10.98.1.200",
                    "VpcId": "vpc-0abc1234",
                    "SubnetIds": ["subnet-00001111222233334"],
                    "PortRanges": ["443"],
                    "Ipv4AddressesPerEni": "4"
                }}),
                ::serde_json::json!({"serviceManaged": {
                    "hostAddress": "10.98.1.200",
                    "vpcId": "vpc-0abc1234",
                    "subnetIds": ["subnet-00001111222233334"],
                    "portRanges": ["443"],
                    "ipv4AddressesPerEni": 4
                }}),
            ),
            (
                "configuration",
                ::serde_json::json!({"Aws": {
                    "AccountId": "000000000000",
                    "AccountType": "monitor",
                    "AssumableRoleArn": "arn:aws:iam::000000000000:role/r"
                }}),
                ::serde_json::json!({"aws": {
                    "accountId": "000000000000",
                    "accountType": "monitor",
                    "assumableRoleArn": "arn:aws:iam::000000000000:role/r"
                }}),
            ),
            (
                "name",
                Value::String("space".to_string()),
                Value::String("space".to_string()),
            ),
        ];
        for (member, declared, expected) in cases {
            let built = declared_member(member, declared)
                .unwrap_or_else(|refusal| panic!("case {member:?}: refused as {refusal:?}"));
            assert_eq!(
                built, *expected,
                "case {member:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// The two ARNs this module builds are the ones that service reports and accepts back: its
    /// own namespace, the region the stack is deployed in, and the resource path the tagging
    /// surface's own `resourceArn` pattern admits.
    #[test]
    fn the_arns_this_module_builds_carry_that_services_own_resource_paths() {
        let account = ::emulator_server::emulator_account_id();
        let cases: &[(String, String)] = &[
            (
                devops_agent_space_arn("us-west-2", "space-1"),
                format!("arn:aws:aidevops:us-west-2:{account}:agentspace/space-1"),
            ),
            (
                devops_agent_private_connection_arn("eu-west-1", "conn-1"),
                format!("arn:aws:aidevops:eu-west-1:{account}:private-connection/conn-1"),
            ),
        ];
        for (built, expected) in cases {
            assert_eq!(
                built, expected,
                "case {expected:?}: expected that ARN, got {built:?}"
            );
        }
    }
}
