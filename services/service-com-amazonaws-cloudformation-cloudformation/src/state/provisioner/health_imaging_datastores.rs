// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS HealthImaging: the medical-imaging DATA STORE an
//! `AWS::HealthImaging::Datastore` declares. One file of [`super`]'s per-type arms, dispatched
//! to by its `Provisioner`.
//!
//! The identity is that service's to mint. `CreateDatastore` takes the store's NAME and no
//! identifier at all, answering the `datastoreId` it drew (`DatastoreId`: `^[0-9a-z]{32}$`),
//! which is what this type's `Ref` returns and the handle every later call on a data store
//! takes — so the create REPLACES the stand-in the naming rules computed
//! ([`super::template::identity_is_service_assigned`] names the type), and the ARN, the status
//! and the two instants the type publishes are read off that service's own
//! `GetDatastore` rather than recomputed here.
//!
//! The creation is not finished when the call answers: a created store is `CREATING` — a status
//! in which that service serves no import into it and refuses its delete — so the resource is
//! held open until it reports the store `ACTIVE` ([`health_imaging_datastore_readiness`]), and
//! its attributes are read again then ([`health_imaging_datastore_ready_attributes`]).
//!
//! The teardown is asynchronous the same way: `DeleteDatastore` leaves the store `DELETING` and
//! that service then reports it `DELETED` before it stops reporting the store at all, so the
//! deletion is finished once its own read of the store answers nothing
//! ([`health_imaging_datastore_removal`]) — which is the point at which a client's own
//! `GetDatastore` for the id the stack published answers that service's modelled 404.

use super::*;

/// AWS HealthImaging's signing name, from its model (`sigv4Name: medical-imaging`, which is
/// also its `awsService.arnNamespace` and its `endpointPrefix`). It speaks `restJson1`, so its
/// calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http` binding
/// declares, naming the operation so a refusal is reported the way that service's own SDK
/// raises it.
pub(in crate::state) const HEALTH_IMAGING_SIGNING_NAME: &str = "medical-imaging";

/// That service's ARN namespace, which a data store's ARN is named under.
pub(in crate::state) const HEALTH_IMAGING_ARN_NAMESPACE: &str = "medical-imaging";

/// The `AWS::<Namespace>::<Resource>` type of a HealthImaging DATA STORE: the data store that
/// service's own `CreateDatastore` makes and `DeleteDatastore` removes.
///
/// `Ref` returns the `DatastoreId` that service minted — the type's primary identifier and the
/// handle every later call on a store takes — and `Fn::GetAtt` reads that id, the store's ARN,
/// the status it is in and the two instants of that service's clock
/// ([`HEALTH_IMAGING_DATASTORE_ATTRIBUTES`]).
pub(in crate::state) const HEALTH_IMAGING_DATASTORE: &str = "AWS::HealthImaging::Datastore";

/// The resource path a data store's ARN carries before the identifier that service minted, and
/// how many characters that identifier holds — both read off the modelled `Arn` pattern
/// (`…:medical-imaging:<region>:<account>:datastore/[0-9a-z]{32}…`), so the STAND-IN the naming
/// rules compute before the create is of that same form.
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_PATH: &str = "datastore";
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_ID_CHARACTERS: usize = 32;

/// The salt that keeps that stand-in apart from every other identifier derived for one
/// resource (`derived_digits`).
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_ID_SALT: &str = "medical-imaging/datastore";

/// The attributes an `AWS::HealthImaging::Datastore` publishes: every value that control plane
/// DECIDES about a data store rather than taking from the declaration — the id it minted, the
/// ARN built around it, the status it reports the store in, and the two instants of its clock,
/// which are exactly the members `GetDatastore` answers that `CreateDatastore` takes no member
/// for.
///
/// Only the id and the ARN are values the naming rules can compute a stand-in for; the status
/// and the instants reach the resource off that service's own read of the store
/// ([`reported_datastore_attributes`]).
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_ATTRIBUTES: &[&str] = &[
    HEALTH_IMAGING_CREATED_AT_ATTRIBUTE,
    HEALTH_IMAGING_DATASTORE_ARN_ATTRIBUTE,
    HEALTH_IMAGING_DATASTORE_ID_ATTRIBUTE,
    HEALTH_IMAGING_DATASTORE_STATUS_ATTRIBUTE,
    HEALTH_IMAGING_UPDATED_AT_ATTRIBUTE,
];

/// The attribute names the type publishes, each spelled as the member that service reports the
/// value in with an upper-cased initial.
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_ARN_ATTRIBUTE: &str = "DatastoreArn";
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_ID_ATTRIBUTE: &str = "DatastoreId";
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_STATUS_ATTRIBUTE: &str = "DatastoreStatus";
pub(in crate::state) const HEALTH_IMAGING_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
pub(in crate::state) const HEALTH_IMAGING_UPDATED_AT_ATTRIBUTE: &str = "UpdatedAt";

/// The `datastoreName` a declaration states, which is the one property this type publishes that
/// its schema also states a spelling for ([`crate::state::property_validation`] holds that row).
pub(in crate::state) const HEALTH_IMAGING_DATASTORE_NAME_PROPERTY: &str = "DatastoreName";

/// The collection that service binds its data stores to, as its own `@http` traits declare:
/// `POST /datastore` creates one and `GET`/`DELETE /datastore/{datastoreId}` read and remove
/// one.
const DATASTORE_URI: &str = "/datastore";

/// The operations this module calls, as that service's own model names them.
const CREATE_DATASTORE: &str = "CreateDatastore";
const GET_DATASTORE: &str = "GetDatastore";
const DELETE_DATASTORE: &str = "DeleteDatastore";

/// The error code that service answers for a data store it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its reads and its deletes) — judged on the
/// CODE and never on a message that carries the request's own values.
const HEALTH_IMAGING_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Every property of `AWS::HealthImaging::Datastore` this arm carries onto the owning API, so a
/// declaration stating one outside the set is REFUSED rather than reported as created without
/// it ([`refuse_unmapped_properties`]).
const DATASTORE_MAPPED_PROPERTIES: &[&str] = &["DatastoreName", "KmsKeyArn", "Tags"];

/// The properties of that type and the member of `CreateDatastore` each is carried as: every
/// one is the member of the same name with a lower-cased initial.
const DATASTORE_MEMBERS: &[(&str, &str)] = &[
    ("DatastoreName", "datastoreName"),
    ("KmsKeyArn", "kmsKeyArn"),
];

/// The member the create answers the identifier it minted in, and the member that service's own
/// read answers the store's whole record in.
const DATASTORE_ID_MEMBER: &str = "datastoreId";
const DATASTORE_PROPERTIES_MEMBER: &str = "datastoreProperties";

/// The members one reported data store carries that this type publishes.
const DATASTORE_ARN_MEMBER: &str = "datastoreArn";
const DATASTORE_STATUS_MEMBER: &str = "datastoreStatus";
const DATASTORE_NAME_MEMBER: &str = "datastoreName";
const KMS_KEY_ARN_MEMBER: &str = "kmsKeyArn";
const CREATED_AT_MEMBER: &str = "createdAt";
const UPDATED_AT_MEMBER: &str = "updatedAt";

/// The member the create takes its tag set as: a `TagMap`, so the set travels as the MAP of key
/// to value that member takes ([`tags_as_map`]) rather than as a list of pairs.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` the create carries (`clientToken`, `@required`, `@length(1..64)`
/// over `[A-Za-z0-9._-]`), and how many characters the one this provisioner sends holds.
///
/// It is DERIVED from the resource's own computed physical id — a function of the stack and the
/// resource's logical id — so a create retried for the same declaration asks for the SAME data
/// store rather than a second one, which is exactly what that member's own ledger is for.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 40;

/// The `DatastoreStatus` a data store SERVES in: the status a created store reaches once that
/// service has brought it up, in which it takes an import and a delete.
const DATASTORE_ACTIVE: &str = "ACTIVE";

/// The `DatastoreStatus` a created store is answered in, in which no work on it is served yet —
/// the one status its creation settles out of.
const DATASTORE_CREATING: &str = "CREATING";

/// Create the data store an `AWS::HealthImaging::Datastore` declares, in the HealthImaging
/// control plane — so a client that deployed the stack reads it back through that service's own
/// `GetDatastore` and `ListDatastores` for the id the stack published, and the tags the
/// declaration asked for are the ones its `ListTagsForResource` answers.
///
/// The declared properties ARE the create's members once their initials are lower-cased
/// ([`DATASTORE_MEMBERS`]), with the declared tags beside the ones CloudFormation gives the
/// resource ([`tags_of`]) as the `TagMap` that call's own `tags` member takes.
///
/// The identity is that service's: the `datastoreId` it answered becomes this resource's
/// physical id — the type's primary identifier, which its `Ref` returns — and the ARN, the
/// status and the two instants are read off that service's own report of the store.
pub(super) async fn create_health_imaging_datastore(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, DATASTORE_MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, DATASTORE_MEMBERS, &mut request);
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            CLIENT_TOKEN_CHARS,
        )),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        HEALTH_IMAGING_SIGNING_NAME,
        region,
        CREATE_DATASTORE,
        "POST",
        DATASTORE_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let datastore_id = match reported_text(&answered, DATASTORE_ID_MEMBER) {
        Some(datastore_id) => datastore_id,
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        None => {
            return Err(Refusal {
                code: UNIDENTIFIED_FAILURE.to_string(),
                message: format!("{CREATE_DATASTORE} answered no {DATASTORE_ID_MEMBER}"),
            })
        }
    };
    let attributes = health_imaging_datastore_ready_attributes(ctx, region, &datastore_id).await?;
    Ok(Created {
        physical_resource_id: Some(datastore_id),
        attributes,
    })
}

/// Whether that service has finished bringing up the data store a stack created.
///
/// A created store is [`DATASTORE_CREATING`] — it serves no import in that status and its own
/// delete of one is refused there — so [`DATASTORE_ACTIVE`] is the status the resource's
/// creation is finished in. Every other status is one no wait brings a NEW store into (a failed
/// create, a store being torn down), and a store that service no longer holds is in the same
/// position, nothing being left to create it.
pub(super) async fn health_imaging_datastore_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = reported_datastore(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "AWS HealthImaging holds no data store {physical_resource_id}"
        )));
    };
    let status = reported_text(&reported, DATASTORE_STATUS_MEMBER).unwrap_or_default();
    if status == DATASTORE_ACTIVE {
        return Ok(Readiness::Ready);
    }
    if status == DATASTORE_CREATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "AWS HealthImaging reports the data store {physical_resource_id} in status {status}"
    )))
}

/// The attributes that service publishes for a data store it now reports up: its own read of
/// the store, read the one way [`reported_datastore_attributes`] reads one.
///
/// A store's status is `CREATING` when the create answers, and the create answers neither the
/// ARN nor either instant, so the type's attributes are read off the store again once that
/// service reports it `ACTIVE`.
pub(super) async fn health_imaging_datastore_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(reported_datastore(ctx, region, physical_resource_id)
        .await?
        .as_ref()
        .map(reported_datastore_attributes)
        .unwrap_or_default())
}

/// Delete the data store a stack created, by the `datastoreId` it was created under — this
/// resource's physical id, which is what `Ref` returns for the type. One that service no longer
/// holds (its modelled 404, judged on the CODE) is already in the state the delete asks for.
pub(super) async fn delete_health_imaging_datastore(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        HEALTH_IMAGING_SIGNING_NAME,
        region,
        DELETE_DATASTORE,
        "DELETE",
        &datastore_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == HEALTH_IMAGING_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether that service has finished removing the data store a stack deleted.
///
/// `DeleteDatastore` does not take the store away while the caller waits: it leaves it
/// `DELETING`, that service then reports it `DELETED`, and only after that does its own read of
/// the store stop answering for the id at all. So the deletion is finished exactly when that
/// read answers nothing — which is when a client's own `GetDatastore` for the id the stack
/// published answers that service's modelled 404 — and every status it still reports the store
/// in is a state to wait out.
pub(super) async fn health_imaging_datastore_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    match reported_datastore(ctx, region, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(reported) => Ok(Removal::Pending(
            reported_text(&reported, DATASTORE_STATUS_MEMBER).unwrap_or_default(),
        )),
    }
}

/// The data store's configuration as that service reports it, for drift detection:
/// `GetDatastore`'s own record, read by the id the stack published, under the properties the
/// type declares those members as. A store it no longer holds was deleted, which is what `None`
/// reports.
///
/// The two members it reports under the names this type declares are the store's NAME and the
/// key its content is encrypted under; a property the read does not report is not evidence of
/// anything ([`super::drift`]).
pub(super) async fn describe_health_imaging_datastore(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(reported_datastore(ctx, region, physical_resource_id)
        .await?
        .map(|reported| {
            reported_as_properties(
                &reported,
                &[
                    ("DatastoreName", DATASTORE_NAME_MEMBER),
                    ("KmsKeyArn", KMS_KEY_ARN_MEMBER),
                ],
            )
        }))
}

/// That service's own report of ONE data store, by the id it minted for it, or `None` where it
/// no longer answers for that id — judged on its own not-found CODE.
async fn reported_datastore(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    datastore_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        HEALTH_IMAGING_SIGNING_NAME,
        region,
        GET_DATASTORE,
        "GET",
        &datastore_uri(datastore_id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(answered.get(DATASTORE_PROPERTIES_MEMBER).cloned()),
        Err(refusal) if refusal.code == HEALTH_IMAGING_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// One reported data store as the attributes its type publishes: the ARN that service minted,
/// the id inside it and the status it reports the store in, with the two instants of its clock
/// rendered beside them.
///
/// EVERY published attribute is answered, including one the report carries no value for: a
/// resource that exists publishes what its type declares, so an absent value is published as
/// the empty one rather than left for the stand-in the naming rules computed before the
/// resource existed to go on standing in for it.
fn reported_datastore_attributes(reported: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member) in [
        (HEALTH_IMAGING_DATASTORE_ARN_ATTRIBUTE, DATASTORE_ARN_MEMBER),
        (HEALTH_IMAGING_DATASTORE_ID_ATTRIBUTE, DATASTORE_ID_MEMBER),
        (
            HEALTH_IMAGING_DATASTORE_STATUS_ATTRIBUTE,
            DATASTORE_STATUS_MEMBER,
        ),
    ] {
        attributes.insert(
            attribute.to_string(),
            reported_text(reported, member).unwrap_or_default(),
        );
    }
    // A CloudFormation attribute is text and a timestamp is a value on the wire, so each
    // instant is rendered the one way this crate renders a reported one ([`instant_text`]).
    for (attribute, member) in [
        (HEALTH_IMAGING_CREATED_AT_ATTRIBUTE, CREATED_AT_MEMBER),
        (HEALTH_IMAGING_UPDATED_AT_ATTRIBUTE, UPDATED_AT_MEMBER),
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

/// One data store's URI, addressed by the `datastoreId` that service minted — its
/// `@httpLabel`, escaped as a single path segment ([`percent_encoded`]) so a value outside that
/// member's own pattern is refused by that operation's own validation rather than addressing
/// another resource.
fn datastore_uri(datastore_id: &str) -> String {
    format!("{DATASTORE_URI}/{}", percent_encoded(datastore_id))
}
