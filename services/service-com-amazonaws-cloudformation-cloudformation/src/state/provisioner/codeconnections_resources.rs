// SPDX-License-Identifier: CC0-1.0

//! The AWS CODECONNECTIONS resources a stack declares: the connection an
//! `AWS::CodeConnections::Connection` declares and the host an `AWS::CodeConnections::Host`
//! declares, each created in AWS CodeConnections itself through that service's own
//! `CreateConnection` / `CreateHost`, read back through `GetConnection` / `GetHost` and
//! removed by `DeleteConnection` / `DeleteHost`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`, with the two
//! type names, the attributes each publishes and their create-only properties beside them, so
//! the registry of recognised types, the return-value catalogue, the primary-identifier
//! reading and the replacement rules cannot spell them differently.
//!
//! ## Why both resources are really created
//!
//! Each create takes the whole declaration — a connection's `ConnectionName`, `ProviderType`
//! and the `HostArn` it is installed on; a host's `Name`, `ProviderType`, `ProviderEndpoint`
//! and `VpcConfiguration` — and answers the ARN that service MINTED for the resource. That
//! ARN is the handle every later call of that service takes (`GetConnection$ConnectionArn`,
//! `DeleteConnection$ConnectionArn`, `GetHost$HostArn`, `UpdateHost$HostArn`,
//! `DeleteHost$HostArn`, and the tagging calls' `ResourceArn`), so it is the resource's
//! physical id and what each type's `Ref` returns —
//! [`super::super::template::identity_is_service_assigned`] names both types for exactly that
//! reason. A stack that reported either created while nothing created it would publish an ARN
//! that resolves to nothing: no connection to hand a pipeline's source stage, no host to
//! install a connection on.
//!
//! ## What each type publishes
//!
//! A connection publishes the ARN that service minted, the `ConnectionStatus` it holds the
//! connection in — `PENDING` for a freshly created one, which only the console handshake
//! moves — and the `OwnerAccountId` the connection belongs to, each read off that service's
//! own report rather than computed here. A host publishes the ARN, the `HostId` inside it and
//! the `Status` that service holds it in.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value: every constraint is AWS CodeConnections' own — a
//! connection name is 1..32 characters and unique in the account, a host name 1..64, a
//! provider type one of the values its enum admits and a `ProviderEndpoint` a URL — so a
//! declaration outside one of them is refused BY that service, and that refusal is what fails
//! the RESOURCE and rolls the stack back rather than publishing an ARN for a resource nothing
//! holds.

use super::*;

/// AWS CodeConnections' signing name, from its model (`sigv4Name: codeconnections`, which is
/// also its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its service shape's own
/// name gives: it speaks `awsJson1_0`, so its calls ride on [`call_json_rpc_named`], naming the
/// operation so a refusal is reported the way that service's own SDK raises it.
pub(in crate::state) const CODECONNECTIONS_SIGNING_NAME: &str = "codeconnections";
const CODECONNECTIONS_TARGET_PREFIX: &str = "CodeConnections_20231201";

/// The two resource types this module provisions. The middle segment is that model's own
/// `awsService.cloudFormationName` (`CodeConnections`).
pub(in crate::state) const CODECONNECTIONS_CONNECTION: &str = "AWS::CodeConnections::Connection";
/// See [`CODECONNECTIONS_CONNECTION`].
pub(in crate::state) const CODECONNECTIONS_HOST: &str = "AWS::CodeConnections::Host";

/// The operations this module calls, as that service's own model names them.
const CREATE_CONNECTION: &str = "CreateConnection";
const GET_CONNECTION: &str = "GetConnection";
const DELETE_CONNECTION: &str = "DeleteConnection";
const CREATE_HOST: &str = "CreateHost";
const GET_HOST: &str = "GetHost";
const UPDATE_HOST: &str = "UpdateHost";
const DELETE_HOST: &str = "DeleteHost";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a connection or a host it does not hold — the
/// modelled 404 of every call addressed by one of those ARNs — which is what says a delete has
/// nothing left to remove and a read has no resource to report. Judged on the CODE and never
/// on a message, which carries the request's own values.
const CODECONNECTIONS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members every call on ONE connection or ONE host addresses it by, and the member the
/// tagging calls address either resource by.
const CONNECTION_ARN_MEMBER: &str = "ConnectionArn";
const HOST_ARN_MEMBER: &str = "HostArn";
const RESOURCE_ARN_MEMBER: &str = "ResourceArn";

/// The member `GetConnection` reports the stored connection itself under, whose members carry
/// what the type publishes.
const REPORTED_CONNECTION: &str = "Connection";

/// The members of that record, and of `GetHost`'s own output, the two types publish as
/// `Fn::GetAtt` attributes.
const CONNECTION_STATUS_MEMBER: &str = "ConnectionStatus";
const OWNER_ACCOUNT_ID_MEMBER: &str = "OwnerAccountId";
const HOST_STATUS_MEMBER: &str = "Status";

/// The member the create takes its tag list in, which the tag read answers one in too, and the
/// member the untag takes the keys to drop in.
const TAGS_MEMBER: &str = "Tags";
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// Every `Fn::GetAtt` attribute an [`CODECONNECTIONS_CONNECTION`] publishes, in the sorted
/// order a resource's own attribute map holds them in: the ARN that service minted — which is
/// also what its `Ref` returns and its primary identifier — beside the status it holds the
/// connection in and the account that owns it.
pub(in crate::state) const CONNECTION_ATTRIBUTES: &[&str] = &[
    CONNECTION_ARN_ATTRIBUTE,
    CONNECTION_STATUS_ATTRIBUTE,
    CONNECTION_OWNER_ACCOUNT_ID_ATTRIBUTE,
];
/// See [`CONNECTION_ATTRIBUTES`].
pub(in crate::state) const CONNECTION_ARN_ATTRIBUTE: &str = "ConnectionArn";
/// See [`CONNECTION_ATTRIBUTES`].
pub(in crate::state) const CONNECTION_STATUS_ATTRIBUTE: &str = "ConnectionStatus";
/// See [`CONNECTION_ATTRIBUTES`].
pub(in crate::state) const CONNECTION_OWNER_ACCOUNT_ID_ATTRIBUTE: &str = "OwnerAccountId";

/// Every `Fn::GetAtt` attribute an [`CODECONNECTIONS_HOST`] publishes, in that same sorted
/// order: the ARN that service minted — its `Ref` and its primary identifier — the id inside
/// that ARN, and the status that service holds the host in.
pub(in crate::state) const HOST_ATTRIBUTES: &[&str] = &[
    HOST_ARN_ATTRIBUTE,
    HOST_ID_ATTRIBUTE,
    HOST_STATUS_ATTRIBUTE,
];
/// See [`HOST_ATTRIBUTES`].
pub(in crate::state) const HOST_ARN_ATTRIBUTE: &str = "HostArn";
/// See [`HOST_ATTRIBUTES`].
pub(in crate::state) const HOST_ID_ATTRIBUTE: &str = "HostId";
/// See [`HOST_ATTRIBUTES`].
pub(in crate::state) const HOST_STATUS_ATTRIBUTE: &str = "Status";

/// The properties of an [`CODECONNECTIONS_CONNECTION`], which are the members of its creating
/// call spelled identically on both sides.
const CONNECTION_NAME_PROPERTY: &str = "ConnectionName";
const PROVIDER_TYPE_PROPERTY: &str = "ProviderType";
const HOST_ARN_PROPERTY: &str = "HostArn";
/// ...and of an [`CODECONNECTIONS_HOST`].
const NAME_PROPERTY: &str = "Name";
const PROVIDER_ENDPOINT_PROPERTY: &str = "ProviderEndpoint";
const VPC_CONFIGURATION_PROPERTY: &str = "VpcConfiguration";
/// The tag set the tagging convention gives both types.
const TAGS_PROPERTY: &str = "Tags";

/// The members `CreateConnection` takes straight from the declaration: the connection's name,
/// the provider it talks to and the host it is installed on, each spelled the same on both
/// sides.
const CONNECTION_CREATE_MEMBERS: &[&str] = &[
    CONNECTION_NAME_PROPERTY,
    HOST_ARN_PROPERTY,
    PROVIDER_TYPE_PROPERTY,
];

/// Every property this layer applies to a connection: those three plus the `Tags` the tagging
/// convention gives the type. A declared property outside this set is refused
/// ([`refuse_unmapped_properties`]) rather than reported as applied by nothing.
const CONNECTION_PROPERTIES: &[&str] = &[
    CONNECTION_NAME_PROPERTY,
    HOST_ARN_PROPERTY,
    PROVIDER_TYPE_PROPERTY,
    TAGS_PROPERTY,
];

/// The members `CreateHost` takes straight from the declaration: the host's name, the provider
/// installed on it, the endpoint it is reached at and the VPC it is reached through.
const HOST_CREATE_MEMBERS: &[&str] = &[
    NAME_PROPERTY,
    PROVIDER_ENDPOINT_PROPERTY,
    PROVIDER_TYPE_PROPERTY,
    VPC_CONFIGURATION_PROPERTY,
];

/// ...and the members `UpdateHost` takes beside the ARN that addresses the host: that call
/// carries the `ProviderEndpoint` and the `VpcConfiguration` of a host it addresses by ARN,
/// and no member renaming it or changing its provider.
const HOST_UPDATE_MEMBERS: &[&str] = &[PROVIDER_ENDPOINT_PROPERTY, VPC_CONFIGURATION_PROPERTY];

/// Every property this layer applies to a host.
const HOST_PROPERTIES: &[&str] = &[
    NAME_PROPERTY,
    PROVIDER_ENDPOINT_PROPERTY,
    PROVIDER_TYPE_PROPERTY,
    TAGS_PROPERTY,
    VPC_CONFIGURATION_PROPERTY,
];

/// The properties a connection is CREATED with and no call of that service changes afterwards:
/// the provider it talks to and the host it is installed on. AWS CodeConnections publishes no
/// update of a connection at all, so a declaration restating either asks for a DIFFERENT
/// connection, which CloudFormation replaces. (Its `ConnectionName` is in that position through
/// [`super::super::template::name_is_create_only`].)
pub(in crate::state) const CONNECTION_REPLACEMENT_PROPERTIES: &[&str] =
    &[HOST_ARN_PROPERTY, PROVIDER_TYPE_PROPERTY];

/// The property a host is CREATED with that `UpdateHost` carries no member for: the provider
/// installed on it. (Its `Name` is in that position through `name_is_create_only`, and the
/// endpoint and the VPC configuration are both members of that update.)
pub(in crate::state) const HOST_REPLACEMENT_PROPERTIES: &[&str] = &[PROVIDER_TYPE_PROPERTY];

/// Create the connection an `AWS::CodeConnections::Connection` declares, so a client that
/// deployed the stack finds it in that service's own `GetConnection` and `ListConnections` —
/// and can hand the published ARN to a pipeline's source stage — rather than reading nothing
/// back for it.
///
/// The connection is recorded in the service that OWNS it, so everything the declaration states
/// is judged by AWS CodeConnections exactly as it is for a client's own call: a name the
/// account already holds a connection under is that service's 409, a name outside its length
/// bound or a provider outside its enum its 400, a `HostArn` naming no host its 404, and an
/// account already at its connection limit its 429 — each failing the RESOURCE and rolling the
/// stack back rather than publishing an ARN for a connection nothing holds.
///
/// What comes back is the ARN that service minted, which no naming rule could compute: it is
/// this resource's physical id and the value of its own `ConnectionArn` attribute, so both are
/// reported off the create's own answer, beside the status and the owning account that
/// service's own read of the created connection reports.
pub(super) async fn create_codeconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, CONNECTION_PROPERTIES)?;
    let mut request = declared_request(&resource.properties, CONNECTION_CREATE_MEMBERS);
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let answered = call_codeconnections(
        ctx,
        region,
        CREATE_CONNECTION,
        &Value::Object(request),
    )
    .await?;
    let Some(connection_arn) = reported_text(&answered, CONNECTION_ARN_MEMBER) else {
        return Err(unanswered(CREATE_CONNECTION, CONNECTION_ARN_MEMBER));
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(
        CONNECTION_ARN_ATTRIBUTE.to_string(),
        connection_arn.clone(),
    );
    // The status and the owning account are that service's own to decide, and the create
    // answers neither — so they are read off its own report of the connection it just made,
    // which is the same read drift detection makes.
    if let Some(reported) = reported_connection(ctx, region, &connection_arn).await? {
        for (attribute, member) in [
            (CONNECTION_STATUS_ATTRIBUTE, CONNECTION_STATUS_MEMBER),
            (
                CONNECTION_OWNER_ACCOUNT_ID_ATTRIBUTE,
                OWNER_ACCOUNT_ID_MEMBER,
            ),
        ] {
            if let Some(value) = reported_text(&reported, member) {
                attributes.insert(attribute.to_string(), value);
            }
        }
    }
    Ok(Created {
        physical_resource_id: Some(connection_arn),
        attributes,
    })
}

/// Create the host an `AWS::CodeConnections::Host` declares, so a client that deployed the
/// stack finds it in that service's own `GetHost` and `ListHosts` — and can install a
/// connection on the published ARN — rather than reading nothing back for it.
///
/// Judged by AWS CodeConnections exactly as a connection is: a name outside its length bound, a
/// provider outside its enum and an endpoint that is not a URL are all that service's 400, and
/// an account at its host limit its 429. The ARN it answers is this resource's physical id and
/// its own `HostArn` attribute; the `HostId` is the segment that ARN carries after its resource
/// path, and the `Status` is read off that service's own report of the created host.
pub(super) async fn create_codeconnections_host(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, HOST_PROPERTIES)?;
    let mut request = declared_request(&resource.properties, HOST_CREATE_MEMBERS);
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let answered =
        call_codeconnections(ctx, region, CREATE_HOST, &Value::Object(request)).await?;
    let Some(host_arn) = reported_text(&answered, HOST_ARN_MEMBER) else {
        return Err(unanswered(CREATE_HOST, HOST_ARN_MEMBER));
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(HOST_ARN_ATTRIBUTE.to_string(), host_arn.clone());
    attributes.insert(HOST_ID_ATTRIBUTE.to_string(), host_id_of(&host_arn));
    if let Some(reported) = reported_host(ctx, region, &host_arn).await? {
        if let Some(status) = reported_text(&reported, HOST_STATUS_MEMBER) {
            attributes.insert(HOST_STATUS_ATTRIBUTE.to_string(), status);
        }
    }
    Ok(Created {
        physical_resource_id: Some(host_arn),
        attributes,
    })
}

/// The `HostId` a host's ARN carries: the segment after the ARN's last `/`, which is the id
/// AWS CodeConnections minted inside it (`HostArn`:
/// `^arn:aws(-[\w]+)*:(codestar-connections|codeconnections):.+:[0-9]{12}:host\/.+$`, whose
/// resource field is `host/<id>`). Read off the ARN rather than asked for, because that
/// service publishes no call answering the id on its own.
fn host_id_of(host_arn: &str) -> String {
    host_arn
        .rsplit('/')
        .next()
        .unwrap_or(host_arn)
        .to_string()
}

/// Apply a CHANGED declaration to the host the stack already created, through the one call
/// that rewrites one: `UpdateHost` takes the host's ARN together with the `ProviderEndpoint`
/// and the `VpcConfiguration`, so the host keeps the ARN the stack published and every
/// connection already installed on it.
///
/// The name and the provider type are no members of that call, so a declaration restating one
/// of them never reaches here: it is a replacement ([`HOST_REPLACEMENT_PROPERTIES`], and the
/// `Name` through `name_is_create_only`). The `Tags` travel separately
/// ([`retag_codeconnections_resource`]).
pub(super) async fn update_codeconnections_host(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, HOST_PROPERTIES)?;
    let mut request = declared_request(declared, HOST_UPDATE_MEMBERS);
    request.insert(
        HOST_ARN_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    call_codeconnections(ctx, region, UPDATE_HOST, &Value::Object(request)).await?;
    // The update answers nothing at all, so the resource keeps the identity it publishes; the
    // status that service holds the host in is re-read, since an update can move it.
    let mut attributes = BTreeMap::new();
    if let Some(reported) = reported_host(ctx, region, &resource.physical_resource_id).await? {
        if let Some(status) = reported_text(&reported, HOST_STATUS_MEMBER) {
            attributes.insert(HOST_STATUS_ATTRIBUTE.to_string(), status);
        }
    }
    Ok(Created::attributes(attributes))
}

/// Delete the connection a stack created, addressed by the ARN it was created under — this
/// resource's physical id. A connection that service no longer holds (its modelled 404) is
/// already in the state the delete asks for.
pub(super) async fn delete_codeconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    tolerate_absence(
        call_codeconnections(
            ctx,
            region,
            DELETE_CONNECTION,
            &handle(CONNECTION_ARN_MEMBER, physical_resource_id),
        )
        .await,
    )
}

/// Delete the host a stack created, addressed by the ARN it was created under. A host that
/// service refuses to delete because connections are still installed on it, or because it is
/// still configuring its VPC, is that service's own refusal — which fails the resource rather
/// than being read as a host that went.
pub(super) async fn delete_codeconnections_host(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    tolerate_absence(
        call_codeconnections(
            ctx,
            region,
            DELETE_HOST,
            &handle(HOST_ARN_MEMBER, physical_resource_id),
        )
        .await,
    )
}

/// A resource that service no longer holds is already in the state a delete asks for; every
/// other refusal is the delete failing.
fn tolerate_absence(answered: Result<Value, Refusal>) -> Result<(), Refusal> {
    match answered {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == CODECONNECTIONS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The connection's configuration as that service reports it, for drift detection: the members
/// of the `Connection` its own `GetConnection` answers, under the property names the type
/// declares them with — so the two documents a drift detection compares are in one spelling and
/// a connection in step with its template is never reported as modified.
///
/// A connection that service no longer holds reports as deleted (`None`). The `Tags` are not
/// reported here, for the reason every arm leaves them out: the record carries none — the tag
/// set is a read of its own — so they are never read as drift against a set this read cannot
/// see.
pub(super) async fn describe_codeconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) = reported_connection(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    Ok(Some(reported_properties(
        &reported,
        CONNECTION_CREATE_MEMBERS,
    )))
}

/// The host's configuration as that service reports it, for drift detection: the members
/// `GetHost` answers, which ARE the type's properties spelled identically.
pub(super) async fn describe_codeconnections_host(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) = reported_host(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    Ok(Some(reported_properties(&reported, HOST_CREATE_MEMBERS)))
}

/// The members `properties` names, as the reported document carries them: a member the report
/// does not carry is left out rather than compared against a value this read cannot see.
fn reported_properties(reported: &Value, properties: &[&str]) -> Value {
    let mut actual = Map::new();
    for property in properties {
        if let Some(value) = reported.get(*property).filter(|value| !value.is_null()) {
            actual.insert((*property).to_string(), value.clone());
        }
    }
    Value::Object(actual)
}

/// Bring the resource's tags to the set this deployment gives it, through that service's own
/// `TagResource`/`UntagResource`: each create's `Tags` list applies to the resource that call
/// makes and to no resource that already exists, and `UpdateHost` carries no tag member at all,
/// so this is the one place the set a carried-forward connection or host ends up carrying is
/// reconciled.
///
/// One arm for both types, because the tagging surface addresses either by the same
/// `ResourceArn` — which is each resource's physical id. Idempotent, as every re-tagging arm
/// is: a resource whose tags already agree with the set yields two empty halves and nothing is
/// called about it. A resource that service no longer holds has no tags to reconcile.
pub(super) async fn retag_codeconnections_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let addressed = handle(RESOURCE_ARN_MEMBER, &resource.physical_resource_id);
    let listed = match call_codeconnections(ctx, region, LIST_TAGS_FOR_RESOURCE, &addressed).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == CODECONNECTIONS_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = declared_tags(&listed);
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        let mut request = tagging_request(&resource.physical_resource_id);
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&added, UPPER_CASED_TAG),
        );
        call_codeconnections(ctx, region, TAG_RESOURCE, &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = tagging_request(&resource.physical_resource_id);
        request.insert(TAG_KEYS_MEMBER.to_string(), tag_keys_as_list(&removed));
        call_codeconnections(ctx, region, UNTAG_RESOURCE, &Value::Object(request)).await?;
    }
    Ok(())
}

/// The connection that service reports for one ARN, or `None` where it holds none — which for a
/// READ is a connection that is gone rather than a failure.
async fn reported_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    connection_arn: &str,
) -> Result<Option<Value>, Refusal> {
    match call_codeconnections(
        ctx,
        region,
        GET_CONNECTION,
        &handle(CONNECTION_ARN_MEMBER, connection_arn),
    )
    .await
    {
        Ok(answered) => Ok(answered.get(REPORTED_CONNECTION).cloned()),
        Err(refusal) if refusal.code == CODECONNECTIONS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The host that service reports for one ARN, whose members ARE that read's whole output.
async fn reported_host(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    host_arn: &str,
) -> Result<Option<Value>, Refusal> {
    match call_codeconnections(ctx, region, GET_HOST, &handle(HOST_ARN_MEMBER, host_arn)).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == CODECONNECTIONS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The request one call on a single resource is addressed by: the one member such a call takes,
/// carrying the ARN that service minted.
fn handle(member: &str, arn: &str) -> Value {
    let mut request = Map::new();
    request.insert(member.to_string(), Value::String(arn.to_string()));
    Value::Object(request)
}

/// The same, as the map a tagging call adds its own member to.
fn tagging_request(arn: &str) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(
        RESOURCE_ARN_MEMBER.to_string(),
        Value::String(arn.to_string()),
    );
    request
}

/// The refusal for a 2xx answer that carried none of the members its own output models.
fn unanswered(operation: &str, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("{operation} answered no {member}"),
    }
}

/// One operation of that service on the awsJson1_0 wire its model declares, named so a refusal
/// is reported the way that service's own SDK raises it.
async fn call_codeconnections(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        CODECONNECTIONS_SIGNING_NAME,
        region,
        AWS_JSON_1_0,
        &format!("{CODECONNECTIONS_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this file provisions is a type a template may DECLARE: a provisioned type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms above.
    #[test]
    fn both_codeconnections_types_are_recognized_and_provisioned() {
        for resource_type in [CODECONNECTIONS_CONNECTION, CODECONNECTIONS_HOST] {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Every member either create carries is a property its type publishes, and every property
    /// the host's update carries travels on its create too: the catalogues cannot drift apart,
    /// which is what keeps a declaration from being reported as applied while a member went
    /// nowhere.
    #[test]
    fn every_carried_property_is_one_its_type_publishes() {
        for (case, carried, published) in [
            (
                CODECONNECTIONS_CONNECTION,
                CONNECTION_CREATE_MEMBERS,
                CONNECTION_PROPERTIES,
            ),
            (CODECONNECTIONS_CONNECTION, CONNECTION_REPLACEMENT_PROPERTIES, CONNECTION_PROPERTIES),
            (CODECONNECTIONS_HOST, HOST_CREATE_MEMBERS, HOST_PROPERTIES),
            (CODECONNECTIONS_HOST, HOST_UPDATE_MEMBERS, HOST_CREATE_MEMBERS),
            (CODECONNECTIONS_HOST, HOST_REPLACEMENT_PROPERTIES, HOST_PROPERTIES),
        ] {
            for property in carried {
                assert!(
                    published.contains(property),
                    "case {case:?}: expected {property:?} to be one this layer applies, got \
                     {published:?}"
                );
            }
        }
    }

    /// A host's `HostId` is the segment its ARN carries after the resource path, whatever that
    /// id looks like: the rows differ in the id's own form and in the partition and Region the
    /// ARN carries.
    #[test]
    fn a_hosts_id_is_the_segment_its_arn_carries() {
        let rows: [(&str, &str, &str); 4] = [
            (
                "the uuid-shaped id that service mints",
                "arn:aws:codeconnections:us-east-1:000000000000:host/11111111-2222-3333-4444-555555555555",
                "11111111-2222-3333-4444-555555555555",
            ),
            (
                "an id of another form",
                "arn:aws:codeconnections:eu-west-1:000000000000:host/my-host_1",
                "my-host_1",
            ),
            (
                "another partition and the legacy namespace",
                "arn:aws-us-gov:codestar-connections:us-gov-west-1:000000000000:host/h1",
                "h1",
            ),
            ("a value carrying no resource path at all", "not-an-arn", "not-an-arn"),
        ];
        for (case, host_arn, expected) in rows {
            let actual = host_id_of(host_arn);
            assert_eq!(
                actual, expected,
                "case {case:?} ({host_arn:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }
}
