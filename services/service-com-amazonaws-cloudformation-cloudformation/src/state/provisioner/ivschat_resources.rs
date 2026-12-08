// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon IVS Chat control plane: the two
//! `AWS::IVSChat::*` resources a template declares. One file of [`super`]'s per-type arms and
//! of its catalogue, dispatched to by its `Provisioner::IvsChatResource` variant, which carries
//! which of the two the declaration is ([`Resource`]).
//!
//! Each is created by that service's own create call — `CreateRoom`,
//! `CreateLoggingConfiguration` — read back by its own `GetRoom` / `GetLoggingConfiguration`,
//! changed by its own `UpdateRoom` / `UpdateLoggingConfiguration` and removed by its own
//! `DeleteRoom` / `DeleteLoggingConfiguration`, over the in-process transport a `restJson1`
//! service is reached on ([`call_rest_json_named`] on the URI each operation's own `@http`
//! binding declares, `POST /<Operation>`). So a resource a stack creates is the same resource a
//! client's own call would have created, and that service's own read reports it.
//!
//! Neither identity is a value a naming rule could compute: both creates take no identifier at
//! all and answer the ARN that service minted — a `RoomArn` or a `LoggingConfigurationArn`,
//! each carrying a resource path and twelve id characters its own pattern fixes — which is why
//! [`super::super::template::identity_is_service_assigned`] names both: the values the naming
//! rules computed for one are stand-ins until its create has answered. That ARN becomes the
//! resource's physical id, the value the type's `Ref` returns, the `Arn` attribute it publishes
//! and the `identifier` every later call on the resource takes.
//!
//! The read-only values the owning service decides travel the same way, read off its own report
//! of the resource the create just made rather than composed here: the `Id` inside either ARN,
//! and a logging configuration's `State`.
//!
//! A declared property IS the member of the same name with its initial lower-cased
//! ([`camel_cased`], which does the same to the members nested inside a structured property),
//! and a declared property no arm maps onto the request is REFUSED rather than dropped, so a
//! stack never reports a resource configured with less than its declaration asked for.
//!
//! The tags CloudFormation gives a resource travel beside the declaration's own on the create
//! itself, as the tag MAP both of those calls take — which is what makes a stack's tags visible
//! through that service's `ListTagsForResource`.

use super::*;

/// Which of the two chat resources a declaration is, carried by the one `Provisioner` variant
/// these arms are reached through so the two share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::IVSChat::Room`.
    Room,
    /// `AWS::IVSChat::LoggingConfiguration`.
    LoggingConfiguration,
}

/// The resource-type names of the two, which the registry of recognised types, the return-value
/// catalogue and the primary-identifier table each key an entry by
/// ([`super::super::template`] re-exports them), re-exported here so an arm names the type it
/// serves by the same const.
pub(in crate::state) use super::super::template::{IVSCHAT_LOGGING_CONFIGURATION, IVSCHAT_ROOM};

/// That service's signing name, from its model (`sigv4Name: ivschat`).
pub(in crate::state) const IVSCHAT_SIGNING_NAME: &str = "ivschat";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read, update and delete it
/// publishes).
const IVSCHAT_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member every read, update and delete of one of these resources addresses it by, which is
/// the ARN that service minted — this resource's physical id (`RoomIdentifier`,
/// `LoggingConfigurationIdentifier`).
const IDENTIFIER_MEMBER: &str = "identifier";

/// The members either create and either read answer the identity of the resource in.
const ARN_MEMBER: &str = "arn";
const ID_MEMBER: &str = "id";

/// The two `Fn::GetAtt` attributes both types publish for that identity.
const ARN_ATTRIBUTE: &str = "Arn";
const ID_ATTRIBUTE: &str = "Id";

/// The tag MAP both of those creates take their tags as (`Tags`, a `map` of key to value).
const TAGS_MEMBER: &str = "tags";

/// The `Tags` property both types publish, which is carried onto the call as [`TAGS_MEMBER`]
/// rather than re-cased with the rest.
const TAGS_PROPERTY: &str = "Tags";

/// Every property of each type these arms carry onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
///
/// Source: each type's own entry in the "AWS resource and property types reference", checked
/// against the create it is passed to (`smithy_query(query="operation",
/// operation="CreateRoom,CreateLoggingConfiguration")`): every property is the member of the
/// same name with a lower-cased initial, which is what [`camel_cased`] produces, so this is the
/// mapping as well as the admitted set.
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::Room => &[
            "Name",
            "LoggingConfigurationIdentifiers",
            "MaximumMessageLength",
            "MaximumMessageRatePerSecond",
            "MessageReviewHandler",
            TAGS_PROPERTY,
        ],
        Resource::LoggingConfiguration => &["Name", "DestinationConfiguration", TAGS_PROPERTY],
    }
}

/// The read-only values the OWNING service decides for a resource of one kind BESIDE its ARN
/// and the id inside it, as `(attribute, member)` pairs: the attribute the type publishes and
/// the member that service's own report of the resource carries it in.
///
/// A room has none: its two published return values are the ARN and the id. A logging
/// configuration's `State` is that service's own — "the state of the logging configuration",
/// which its create answers `ACTIVE` and its own update moves — so it reaches the resource off
/// its report of the configuration rather than being composed here.
fn reported_attributes_of(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Room => &[],
        Resource::LoggingConfiguration => &[("State", "state")],
    }
}

/// The SCALAR and list members one read reports under the names the type declares them as,
/// which is part of what a drift read compares the declaration against. Every one of them is
/// the member of the same name with a lower-cased initial, exactly as the create's are.
fn drift_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Room => &[
            ("Name", "name"),
            ("MaximumMessageLength", "maximumMessageLength"),
            ("MaximumMessageRatePerSecond", "maximumMessageRatePerSecond"),
            (
                "LoggingConfigurationIdentifiers",
                "loggingConfigurationIdentifiers",
            ),
        ],
        Resource::LoggingConfiguration => &[("Name", "name")],
    }
}

/// The STRUCTURED member one read reports, as the `(property, member)` pair it is declared and
/// answered under, for the kinds that publish one.
///
/// It is read back the same way the create wrote it, with every member's initial upper-cased
/// again ([`upper_initialled`]), so a drift read compares the declaration against the document
/// that service answered rather than against a re-casing of it.
fn drift_structure(resource_kind: Resource) -> Option<(&'static str, &'static str)> {
    match resource_kind {
        Resource::Room => Some(("MessageReviewHandler", "messageReviewHandler")),
        Resource::LoggingConfiguration => {
            Some(("DestinationConfiguration", "destinationConfiguration"))
        }
    }
}

/// Create the chat resource a declaration of either type asks for, so a client that read the
/// stack's outputs finds it in that service's own `GetRoom` / `GetLoggingConfiguration`,
/// `ListRooms` / `ListLoggingConfigurations` and `ListTagsForResource`.
///
/// Everything the declaration states is resolved by that service exactly as it is for a
/// client's own call: a name outside the pattern a room name admits, a message limit outside
/// the range that call states, a review handler that is no Lambda function ARN, a log group or
/// bucket name its destination does not accept — each is that service's refusal, which fails
/// the resource and rolls the stack back rather than publishing an ARN for a resource nothing
/// holds.
///
/// The identity in force is that service's: the ARN its create minted becomes this resource's
/// physical id — the value the type's `Ref` returns and the `identifier` every later call on
/// the resource takes — and it is published as the `Arn` attribute beside the id inside it and
/// the read-only values that service decided for the resource.
pub(super) async fn create_ivschat_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    for property in mapped_properties(resource_kind) {
        if *property == TAGS_PROPERTY {
            continue;
        }
        if let Some(value) = properties.get(*property) {
            // The property IS the member with a lower-cased initial, and so is every member
            // nested inside a structured one, which is the one re-casing this file does.
            request.insert(lower_initial(property), camel_cased(value, 0)?);
        }
    }
    // Both creates take a tag MAP of their own, so a resource a stack creates carries the tags
    // CloudFormation gives it beside the ones its declaration asks for — the set a client then
    // reads back with `ListTagsForResource`.
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }

    let create = create_operation(resource_kind);
    let answered = call_ivschat(ctx, region, create, Some(&Value::Object(request))).await?;
    let arn = reported_text(&answered, ARN_MEMBER)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            // There would be nothing for the stack to publish and no handle a client could call
            // that service with, so this is a failed create rather than a created resource.
            code: "InternalFailure".to_string(),
            message: format!(
                "the Amazon IVS Chat control plane answered {create} without an {ARN_MEMBER}"
            ),
        })?;

    // The values the stack publishes are the ones that service reports for the resource it just
    // created: reading them back is also what establishes that the ARN the stack is about to
    // publish is one that service resolves. A resource it does not report right after it
    // answered the create is a FAILED create rather than a created one — the resource would
    // otherwise keep the ARN the naming rules computed as a stand-in, and the stack would
    // publish an ARN the owning service resolves nothing for.
    let read = read_operation(resource_kind);
    let reported = reported_resource(ctx, region, resource_kind, &arn)
        .await?
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "the Amazon IVS Chat control plane answered a created resource that its own \
                 {read} does not report"
            ),
        })?;
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: attributes_of(resource_kind, &reported, &arn),
    })
}

/// Apply a changed declaration to the chat resource the stack created, through the one call of
/// that service that changes a resource of that kind.
///
/// `UpdateRoom` takes a room's `identifier` with a new `name`, message limits, review handler
/// and logging configurations, and `UpdateLoggingConfiguration` takes a configuration's
/// `identifier` with a new `name` and `destinationConfiguration` — so a declaration restating
/// any of those is applied to the resource rather than replacing it. Neither type has a
/// create-only property ([`super::super::template::replacement_properties`]).
pub(super) async fn update_ivschat_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let (operation, members) = update_members(resource_kind);
    let arn = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert(IDENTIFIER_MEMBER.to_string(), Value::String(arn.clone()));
    for property in members {
        if let Some(value) = declared.get(*property) {
            request.insert(lower_initial(property), camel_cased(value, 0)?);
        }
    }
    call_ivschat(ctx, region, operation, Some(&Value::Object(request))).await?;
    // What the resource now reports is read off that service's own report of it, so the
    // attributes the stack publishes after a change are the ones a client's own read answers.
    let reported = reported_resource(ctx, region, resource_kind, &arn)
        .await?
        .unwrap_or(Value::Null);
    Ok(Some(Created::attributes(attributes_of(
        resource_kind,
        &reported,
        &arn,
    ))))
}

/// Delete the chat resource a stack created, by the ARN it was created under — this resource's
/// physical id.
///
/// One that service no longer holds (`ResourceNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own values) is already in the state the delete asks
/// for.
pub(super) async fn delete_ivschat_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(
        IDENTIFIER_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    match call_ivschat(
        ctx,
        region,
        delete_operation(resource_kind),
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == IVSCHAT_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as that service reports it, for drift detection: its own read
/// of the resource this physical id names, under the properties the type declares those members
/// as. One that service no longer holds was deleted, which is what `None` reports.
///
/// A property the read does not report is not evidence of anything ([`super::drift`]), which is
/// why only the members each read really answers are mapped.
pub(super) async fn describe_ivschat_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) = reported_resource(ctx, region, resource_kind, physical_resource_id).await?
    else {
        return Ok(None);
    };
    let mut properties = reported_as_properties(&reported, drift_members(resource_kind));
    if let Some((property, member)) = drift_structure(resource_kind) {
        if let (Value::Object(carried), Some(document)) =
            (&mut properties, reported.get(member))
        {
            carried.insert(property.to_string(), upper_initialled(document, 0)?);
        }
    }
    Ok(Some(properties))
}

/// Which of the two a resource type is, or `None` for a type that is neither — which is what
/// leaves every other type to the answer [`super::provisioner_for`] already gave it.
pub(super) fn ivschat_provisioner_for(resource_type: &str) -> Option<Resource> {
    match resource_type {
        IVSCHAT_ROOM => Some(Resource::Room),
        IVSCHAT_LOGGING_CONFIGURATION => Some(Resource::LoggingConfiguration),
        _ => None,
    }
}

/// The attributes one reported resource gives the stack: the ARN that service minted and the id
/// inside it, plus the read-only values it decided for the resource
/// ([`reported_attributes_of`]).
///
/// A read-only value that service reports as nothing — or does not report at all, which is the
/// same statement about a value it has not drawn — is published EMPTY rather than left to the
/// stand-in the naming rules computed: what the type publishes is what that service answers for
/// the resource.
fn attributes_of(
    resource_kind: Resource,
    reported: &Value,
    arn: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(ARN_ATTRIBUTE.to_string(), arn.to_string());
    for (attribute, member) in [(ID_ATTRIBUTE, ID_MEMBER)]
        .into_iter()
        .chain(reported_attributes_of(resource_kind).iter().copied())
    {
        let value = reported
            .get(member)
            .and_then(scalar_text)
            .unwrap_or_default();
        attributes.insert(attribute.to_string(), value);
    }
    attributes
}

/// That service's own report of ONE resource, by the ARN it minted for it, or `None` where it
/// no longer holds one under that ARN — judged on its own not-found CODE.
async fn reported_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        IDENTIFIER_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    match call_ivschat(
        ctx,
        region,
        read_operation(resource_kind),
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == IVSCHAT_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Call one operation of that service on the `restJson1` wire its model declares, on the URI
/// that operation's own `@http` binding states (`POST /<Operation>` for every one of them) and
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
async fn call_ivschat(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        IVSCHAT_SIGNING_NAME,
        region,
        operation,
        "POST",
        &format!("/{operation}"),
        request,
    )
    .await
}

/// The call that creates a resource of one kind.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Room => "CreateRoom",
        Resource::LoggingConfiguration => "CreateLoggingConfiguration",
    }
}

/// The call that reads ONE resource of one kind, which is where the ARN, the id and the
/// read-only values the stack publishes are read from.
fn read_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Room => "GetRoom",
        Resource::LoggingConfiguration => "GetLoggingConfiguration",
    }
}

/// The call that removes a resource of one kind.
fn delete_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Room => "DeleteRoom",
        Resource::LoggingConfiguration => "DeleteLoggingConfiguration",
    }
}

/// The call that changes a resource of one kind and the properties it takes.
fn update_members(resource_kind: Resource) -> (&'static str, &'static [&'static str]) {
    match resource_kind {
        Resource::Room => (
            "UpdateRoom",
            &[
                "Name",
                "LoggingConfigurationIdentifiers",
                "MaximumMessageLength",
                "MaximumMessageRatePerSecond",
                "MessageReviewHandler",
            ],
        ),
        Resource::LoggingConfiguration => (
            "UpdateLoggingConfiguration",
            &["Name", "DestinationConfiguration"],
        ),
    }
}
