// SPDX-License-Identifier: CC0-1.0

//! `AWS::IoT::Stream` and `AWS::IoT::OTAUpdate`: the stream a stack declares for delivering a
//! file to devices in chunks, and the over-the-air update it deploys from one — each created
//! in AWS IoT itself.
//!
//! This is the per-type half of provisioning for two resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives
//! in its own module beside [`super::iot_provisioning_resources`] for the reason that module
//! records — the catalogue file is far past the length a change to this repository may touch
//! — and is reached through the same seam ([`super::Owner`]).
//!
//! ## Why each resource is really created
//!
//! A STREAM is what carries a file to a device: `CreateStream` records the files an IoT stream
//! serves from Amazon S3 and the role IoT reads them under, and `DescribeStream`,
//! `UpdateStream` and `DeleteStream` each address one by the `streamId` it was created under.
//! An OTA UPDATE is a deployment: `CreateOTAUpdate` makes the update AND the AWS IoT job that
//! delivers it to the targeted things, so a device polling the jobs data plane finds the job
//! the update deployed. A stack that reported either created while nothing created it
//! publishes an id and an ARN resolving to nothing: no stream for a device to fetch, no job
//! for one to execute, and a second stack declaring the same id accepted where AWS IoT refuses
//! it with `ResourceAlreadyExistsException`.
//!
//! Creating each where it belongs is also what makes every refusal the owning service's own —
//! including the one this issue's negative path turns on: a stream whose declared file names
//! an Amazon S3 object that does not exist is refused by `CreateStream` at PROVISIONING time,
//! which fails the resource and rolls the stack back, rather than being refused as a template
//! format error before the stack exists.
//!
//! ## The properties
//!
//! Each type's properties are the members of its own create with the initial letter
//! upper-cased, all the way down ([`api_members`]) — a stream's `Files[].S3Location.Bucket`
//! is that call's `files[].s3Location.bucket`, an update's
//! `Files[].FileLocation.Stream.StreamId` its `files[].fileLocation.stream.streamId` — so
//! every nested structure either call models reaches the owning service under that service's
//! own member names rather than through a per-member table that would silently drop the ones
//! it had not been taught. Two things that walk does not do: a member whose map keys are the
//! CALLER's ([`CALLER_KEYED_MEMBERS`]) keeps its keys exactly as declared, and a scalar the
//! API models as a number is read as one ([`NUMBER_MEMBERS`]) so a template that wrote it as
//! text — which is every value a `Ref` to a `String` parameter yields — still states the value
//! the API takes.
//!
//! The id each type names its resource with (`StreamId`, `OtaUpdateId`) is the identifier the
//! resource is created UNDER rather than a member of the create's body — both calls bind it as
//! their `@httpLabel`. A declaration that names none is created under the identifier
//! CloudFormation computed for the resource.
//!
//! What each type PUBLISHES for it differs: an OTA update's `Ref` is that id, while a stream's
//! "Ref returns the stream ARN" — the ARN built around the id
//! ([`crate::state::template::return_values`] computes it) — so the id every call of the owning
//! service binds is read back out of the published identity ([`addressed_id`]).
//!
//! `Tags` travel as the `TagList` both creates take ([`insert_tags`]).
//!
//! A declared property this arm does not apply is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its
//! declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## When each resource is finished
//!
//! A stream EXISTS from the moment `CreateStream` answers. An OTA update does not:
//! `CreateOTAUpdate` answers it in a non-terminal status, so the resource is held open on that
//! service's own report of the update ([`readiness`]) and the status the type publishes is read
//! again once it has settled ([`ready_attributes`]).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    applicable_tags, call_rest_json_named, lower_camel, percent_encoded, upper_camel, Created,
    Readiness, Refusal, Removal,
};
use crate::state::provisioner::tags_of;
use crate::state::StoredResource;

/// The resource types this module provisions.
pub(crate) const IOT_STREAM: &str = "AWS::IoT::Stream";
pub(crate) const IOT_OTA_UPDATE: &str = "AWS::IoT::OTAUpdate";

/// The property each type names its resource with, which is the identifier the resource is
/// created under rather than a member of the create's body
/// ([`crate::state::template::declared_name_property`] reads it as the physical id).
pub(crate) const STREAM_ID: &str = "StreamId";
pub(crate) const OTA_UPDATE_ID: &str = "OtaUpdateId";

/// The SigV4 signing name of the service that owns both, which is what routes the in-process
/// call to AWS IoT's own handlers (that model's `sigv4Name`/`endpointPrefix`,
/// `smithy_query(query="service_info")`). It speaks `restJson1`, so each call is a method and
/// a URI rather than an `X-Amz-Target`.
const IOT_SIGNING_NAME: &str = "iot";

/// The error code AWS IoT answers for a stream or an OTA update it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its reads, updates and deletes), which is
/// what says a delete has nothing left to remove and a read has nothing to report.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the
/// same one the catalogue's arms use for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The operations this module calls, as AWS IoT's own model names them — named on every call
/// so a refusal is reported the way that service's own SDK raises it, which states the
/// OPERATION that was refused ([`super::sdk_diagnostics`]).
const CREATE_STREAM: &str = "CreateStream";
const DESCRIBE_STREAM: &str = "DescribeStream";
const UPDATE_STREAM: &str = "UpdateStream";
const DELETE_STREAM: &str = "DeleteStream";
const CREATE_OTA_UPDATE: &str = "CreateOTAUpdate";
const GET_OTA_UPDATE: &str = "GetOTAUpdate";
const DELETE_OTA_UPDATE: &str = "DeleteOTAUpdate";

/// Which of the two types one resource is.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::IoT::Stream`.
    Stream,
    /// `AWS::IoT::OTAUpdate`.
    OtaUpdate,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        IOT_STREAM => Some(Kind::Stream),
        IOT_OTA_UPDATE => Some(Kind::OtaUpdate),
        _ => None,
    }
}

/// Every property `AWS::IoT::Stream` publishes. A declared property this list does not carry
/// is one no call here applies, and is refused rather than dropped.
const STREAM_PROPERTIES: &[&str] = &["Description", "Files", "RoleArn", STREAM_ID, "Tags"];

/// The properties of `AWS::IoT::Stream` that travel in `CreateStream`'s and `UpdateStream`'s
/// BODY: every one the type publishes but the `StreamId` those calls bind as their URI label
/// and the `Tags`, which are added by [`insert_tags`].
const STREAM_BODY_PROPERTIES: &[&str] = &["Description", "Files", "RoleArn"];

/// Every property `AWS::IoT::OTAUpdate` publishes, judged the same way.
const OTA_UPDATE_PROPERTIES: &[&str] = &[
    "AdditionalParameters",
    "AwsJobAbortConfig",
    "AwsJobExecutionsRolloutConfig",
    "AwsJobPresignedUrlConfig",
    "AwsJobTimeoutConfig",
    "Description",
    "Files",
    OTA_UPDATE_ID,
    "Protocols",
    "RoleArn",
    "Tags",
    "TargetSelection",
    "Targets",
];

/// The properties of `AWS::IoT::OTAUpdate` that travel in `CreateOTAUpdate`'s BODY: every one
/// the type publishes but the `OtaUpdateId` that call binds as its URI label and the `Tags`,
/// which are added by [`insert_tags`].
const OTA_UPDATE_BODY_PROPERTIES: &[&str] = &[
    "AdditionalParameters",
    "AwsJobAbortConfig",
    "AwsJobExecutionsRolloutConfig",
    "AwsJobPresignedUrlConfig",
    "AwsJobTimeoutConfig",
    "Description",
    "Files",
    "Protocols",
    "RoleArn",
    "TargetSelection",
    "Targets",
];

/// The properties of `AWS::IoT::OTAUpdate` no call of the owning service changes on an update
/// that already exists, so a declaration restating one asks for a DIFFERENT update, which
/// CloudFormation replaces ([`crate::state::template::replacement_properties`] reads this list
/// rather than carrying a copy of it).
///
/// That is every property the create carries ([`OTA_UPDATE_BODY_PROPERTIES`]): AWS IoT
/// publishes `CreateOTAUpdate`, `GetOTAUpdate`, `ListOTAUpdates` and `DeleteOTAUpdate` for one
/// and no update call at all (`smithy_query(query="list_operations")` names no
/// `UpdateOTAUpdate`), while a resource's `Tags` are reached by that service's own tagging
/// calls and are not here. The `OtaUpdateId` is not here either: the name is in that position
/// for every type whose owning service cannot rename the resource and is read from the
/// declaration rather than catalogued ([`crate::state::template::name_is_create_only`]).
pub(in crate::state) const OTA_UPDATE_REPLACEMENT_PROPERTIES: &[&str] = OTA_UPDATE_BODY_PROPERTIES;

/// The two members AWS IoT's own `Tag` structure spells a tag's key and value with
/// (`smithy_query(query="shape",shape="Tag")`).
const TAG_MEMBERS: (&str, &str) = ("Key", "Value");

/// The member both creates take their tag list under.
const TAGS_MEMBER: &str = "tags";

/// The members whose value is a map whose KEYS are the caller's own rather than the model's, so
/// the key-case rule [`api_members`] applies must not touch them.
///
/// Source: `OTAUpdateFile$attributes` ("a list of name-attribute pairs", an `AttributesMap`)
/// and `CreateOTAUpdate$additionalParameters` ("a collection of name/value pairs", an
/// `AdditionalParameterMap`) — the only maps of caller-chosen keys in either type's tree; every
/// other nested member of both is a structure or a list of structures, whose keys ARE the
/// model's.
const CALLER_KEYED_MEMBERS: &[&str] = &["AdditionalParameters", "Attributes"];

/// The members of either tree the API models as a NUMBER, which a template may write as a
/// quoted scalar or feed through a `Ref` to a `String` parameter — every value of one arrives
/// as text.
///
/// Source: the integer, long and double members of the two creates' own trees —
/// `StreamFile$fileId` and `Stream$fileId`, `OTAUpdateFile$fileType`,
/// `AwsJobPresignedUrlConfig$expiresInSec`,
/// `AwsJobExecutionsRolloutConfig$maximumPerMinute`,
/// `AwsJobExponentialRolloutRate$baseRatePerMinute`/`$incrementFactor`,
/// `AwsJobRateIncreaseCriteria$numberOfNotifiedThings`/`$numberOfSucceededThings`,
/// `AwsJobTimeoutConfig$inProgressTimeoutInMinutes` and
/// `AwsJobAbortCriteria$thresholdPercentage`/`$minNumberOfExecutedThings`.
const NUMBER_MEMBERS: &[&str] = &[
    "BaseRatePerMinute",
    "ExpiresInSec",
    "FileId",
    "FileType",
    "IncrementFactor",
    "InProgressTimeoutInMinutes",
    "MaximumPerMinute",
    "MinNumberOfExecutedThings",
    "NumberOfNotifiedThings",
    "NumberOfSucceededThings",
    "ThresholdPercentage",
];

/// How deep a declared document is mapped. The declaration is a caller's document, so its
/// nesting is caller-controlled, while either create's own tree is a handful of levels deep
/// (the deepest the model has is `files -> file -> codeSigning -> startSigningJobParameter ->
/// destination -> s3Destination -> bucket`). Far above any declaration of these types, and
/// what keeps the walk below finite whatever a template nested: past it the value is carried
/// exactly as written, so nothing of the declaration is dropped and the owning service's own
/// validation is what judges it.
const MAX_PROPERTY_DEPTH: usize = 32;

/// The attribute each type publishes the ARN of its resource through (`Arn`), and the members
/// AWS IoT's own answers carry that ARN under.
pub(in crate::state) const ARN_ATTRIBUTE: &str = "Arn";
const STREAM_ARN_MEMBER: &str = "streamArn";
const OTA_UPDATE_ARN_MEMBER: &str = "otaUpdateArn";

/// The remaining attributes `AWS::IoT::Stream` publishes ("Id: the stream ID") and
/// `AWS::IoT::OTAUpdate` does ("AwsIotJobArn"/"AwsIotJobId": the IoT job the update deployed,
/// "OtaUpdateId" and "OtaUpdateStatus"), read off the members those answers carry them under.
pub(in crate::state) const STREAM_ID_ATTRIBUTE: &str = "Id";
/// Every `Fn::GetAtt` attribute an `AWS::IoT::Stream` publishes, in the sorted order a
/// resource's own attribute map holds them in: the ARN that is also its `Ref`, and the id the
/// ARN carries ([`crate::state::template::published_attribute_names`] reads this list).
pub(in crate::state) const STREAM_ATTRIBUTE_NAMES: &[&str] =
    &[ARN_ATTRIBUTE, STREAM_ID_ATTRIBUTE];
const STREAM_ID_MEMBER: &str = "streamId";
const AWS_IOT_JOB_ARN_ATTRIBUTE: &str = "AwsIotJobArn";
const AWS_IOT_JOB_ARN_MEMBER: &str = "awsIotJobArn";
const AWS_IOT_JOB_ID_ATTRIBUTE: &str = "AwsIotJobId";
const AWS_IOT_JOB_ID_MEMBER: &str = "awsIotJobId";
const OTA_UPDATE_ID_ATTRIBUTE: &str = "OtaUpdateId";
const OTA_UPDATE_ID_MEMBER: &str = "otaUpdateId";
const OTA_UPDATE_STATUS_ATTRIBUTE: &str = "OtaUpdateStatus";
const OTA_UPDATE_STATUS_MEMBER: &str = "otaUpdateStatus";

/// The `(attribute, member)` pairs a stream's and an update's published values are read off
/// their owning service's own answers by.
const STREAM_ATTRIBUTES: &[(&str, &str)] = &[
    (ARN_ATTRIBUTE, STREAM_ARN_MEMBER),
    (STREAM_ID_ATTRIBUTE, STREAM_ID_MEMBER),
];
const OTA_UPDATE_ATTRIBUTES: &[(&str, &str)] = &[
    (ARN_ATTRIBUTE, OTA_UPDATE_ARN_MEMBER),
    (AWS_IOT_JOB_ARN_ATTRIBUTE, AWS_IOT_JOB_ARN_MEMBER),
    (AWS_IOT_JOB_ID_ATTRIBUTE, AWS_IOT_JOB_ID_MEMBER),
    (OTA_UPDATE_ID_ATTRIBUTE, OTA_UPDATE_ID_MEMBER),
    (OTA_UPDATE_STATUS_ATTRIBUTE, OTA_UPDATE_STATUS_MEMBER),
];

/// The members each read answers the resource's own record under
/// (`DescribeStream$streamInfo`, `GetOTAUpdate$otaUpdateInfo`).
const STREAM_INFO_MEMBER: &str = "streamInfo";
const OTA_UPDATE_INFO_MEMBER: &str = "otaUpdateInfo";

/// The member a read of an OTA update answers the error behind a failed one under, and the
/// member inside it that carries the sentence (`OTAUpdateInfo$errorInfo`, `ErrorInfo$message`).
const ERROR_INFO_MEMBER: &str = "errorInfo";
const ERROR_MESSAGE_MEMBER: &str = "message";

/// The statuses AWS IoT reports an OTA update in, from that service's own `OTAUpdateStatus`
/// enum: the two the creation passes through, the one it ends in, and the one it fails in.
const OTA_UPDATE_CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const OTA_UPDATE_CREATE_FAILED: &str = "CREATE_FAILED";

/// The members a read of a stream reports its declaration back under, paired with the property
/// each is declared as — which is the same name up to the initial's case, so a drift read maps
/// the answer onto the property vocabulary by the inverse of the walk the create maps forward
/// by ([`property_document`]).
///
/// The record's own identity and clock (`streamId`, `streamArn`, `streamVersion`, `createdAt`,
/// `lastUpdatedAt`) are no properties of the type, so they are not compared.
const REPORTED_STREAM_MEMBERS: &[(&str, &str)] = &[
    ("Description", "description"),
    ("Files", "files"),
    ("RoleArn", "roleArn"),
];

/// The same for an OTA update, whose read answers the declaration's members under its own
/// names — with the files under `otaUpdateFiles` where the type publishes `Files`.
const REPORTED_OTA_UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("AdditionalParameters", "additionalParameters"),
    ("AwsJobExecutionsRolloutConfig", "awsJobExecutionsRolloutConfig"),
    ("AwsJobPresignedUrlConfig", "awsJobPresignedUrlConfig"),
    ("Description", "description"),
    ("Files", "otaUpdateFiles"),
    ("Protocols", "protocols"),
    ("TargetSelection", "targetSelection"),
    ("Targets", "targets"),
];

/// Create the stream or the OTA update a declaration states, in AWS IoT itself — so the id the
/// stack publishes is one that service answers for, a device really finds the file or the job
/// the stack deployed, and a second stack declaring the same id is refused by the service that
/// owns it.
///
/// `Err` is the owning service's own refusal of the create, which is what the resource fails
/// with: an id the account already holds, a role it will not assume, a declared file pointing
/// at an Amazon S3 object it cannot read, a target naming no thing.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, properties(kind))?;
    let mut request = api_members_of(&resource.properties, body_properties(kind));
    insert_tags(&mut request, &resource.properties, propagated);
    let answered = call_iot(
        ctx,
        region,
        create_operation(kind),
        "POST",
        &resource_uri(kind, &resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::attributes(reported_attributes(
        &answered,
        attributes(kind),
    )))
}

/// Whether the owning service reports the created resource ready.
///
/// A STREAM exists from the moment `CreateStream` answers: `DescribeStream` resolves it and a
/// device may fetch its files at once, so nothing is asked and nothing waits. An OTA UPDATE is
/// answered in a status its creation is still in (`CREATE_PENDING`), so it is held open on that
/// service's own report of the update until it reaches the one that service reports a created
/// update in — and a report of `CREATE_FAILED` fails the resource with that service's own
/// account of why rather than waiting the window out.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    if kind == Kind::Stream {
        return Ok(Readiness::Ready);
    }
    let Some(reported) = read_record(ctx, region, kind, physical_resource_id).await? else {
        return Ok(Readiness::Ready);
    };
    let status = reported
        .get(OTA_UPDATE_STATUS_MEMBER)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if status == OTA_UPDATE_CREATE_COMPLETE || status.is_empty() {
        return Ok(Readiness::Ready);
    }
    if status == OTA_UPDATE_CREATE_FAILED {
        // The PROVIDER's own sentence about the resource is what that service reported: the
        // error it recorded for the failed update where it recorded one, and the status alone
        // where it did not.
        let reason = reported
            .get(ERROR_INFO_MEMBER)
            .and_then(|error| error.get(ERROR_MESSAGE_MEMBER))
            .and_then(Value::as_str)
            .filter(|message| !message.is_empty())
            .map_or(status, ToString::to_string);
        return Ok(Readiness::Failed(reason));
    }
    Ok(Readiness::Pending(status))
}

/// The attributes the owning service publishes for a resource it now reports up.
///
/// A stream's `Arn` and `Id` are the ones its own create answered, so there is nothing left to
/// read for one. An OTA update's STATUS is the one it was created in — a status its creation
/// was still passing through — so the values the type publishes are read again off that
/// service's own report of the settled update.
pub(super) async fn ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    if kind == Kind::Stream {
        return Ok(BTreeMap::new());
    }
    let Some(reported) = read_record(ctx, region, kind, physical_resource_id).await? else {
        return Ok(BTreeMap::new());
    };
    Ok(reported_attributes(&reported, attributes(kind)))
}

/// Whether the owning service has finished removing a deleted resource.
///
/// Nothing is asked: `DeleteStream` takes the stream away as it answers, and `DeleteOTAUpdate`
/// removes the update's record — and the job it deployed — as it answers too, so AWS IoT
/// reports no state a deleted one is still being removed in.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Apply a CHANGED declaration to the resource the stack already has.
///
/// A STREAM takes one through `UpdateStream`, the call that takes the stream's id together with
/// the description, the files and the role a live stream may be given anew — so every property
/// but its id reaches the stream in place and the stream keeps its identity, its ARN and the
/// version AWS IoT keeps it at.
///
/// An OTA UPDATE takes none: AWS IoT publishes no call that edits one, so every property of the
/// type is create-only ([`OTA_UPDATE_REPLACEMENT_PROPERTIES`]) and a changed declaration
/// reaches the algorithm above as a REPLACEMENT instead. `Ok(None)` is what says so for a
/// change that reaches here anyway, rather than a success that dropped the caller's change.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if kind == Kind::OtaUpdate {
        return Ok(None);
    }
    // The DECLARED document, not the record's: by the time this is reached the resource
    // carries the properties it was CREATED with, so a property the new declaration introduces
    // is only in `declared`.
    refuse_unapplied_properties(declared, &resource.resource_type, properties(kind))?;
    let request = api_members_of(declared, body_properties(kind));
    let answered = call_iot(
        ctx,
        region,
        UPDATE_STREAM,
        "PUT",
        &resource_uri(kind, &resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(
        &answered,
        attributes(kind),
    ))))
}

/// Delete the resource a stack created, addressed by the id it was created under.
///
/// A resource the owning service no longer holds is already in the state the delete asks for,
/// judged on the CODE and never on a message, so a teardown that runs twice is not a failure.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    match call_iot(
        ctx,
        region,
        delete_operation(kind),
        "DELETE",
        &resource_uri(kind, &resource.physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as the owning service reports it, for drift detection.
///
/// Each read answers the record one level in, under the member that carries it, whose members
/// are the type's own properties with a lower-case initial — so the answer maps back onto the
/// property vocabulary by the inverse of the walk the create maps forward by
/// ([`property_document`]). A resource the owning service no longer holds was deleted
/// ([`NOT_FOUND`]).
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) =
        read_record(ctx, region, kind, &resource.physical_resource_id).await?
    else {
        return Ok(None);
    };
    let mut configuration = Map::new();
    configuration.insert(
        name_property(kind).to_string(),
        Value::String(addressed_id(kind, &resource.physical_resource_id).to_string()),
    );
    for (property, member) in reported_members(kind) {
        if let Some(value) = reported.get(*member) {
            configuration.insert((*property).to_string(), property_document(value));
        }
    }
    Ok(Some(Value::Object(configuration)))
}

/// The record AWS IoT holds under `physical_resource_id`, read off its own read of the
/// resource, or `None` when it holds none ([`NOT_FOUND`], judged on the CODE).
async fn read_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_iot(
        ctx,
        region,
        read_operation(kind),
        "GET",
        &resource_uri(kind, physical_resource_id),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(answered.get(record_member(kind)).cloned())
}

/// The URI the per-resource operations of each type are bound to (`/streams/{streamId}`,
/// `/otaUpdates/{otaUpdateId}`, those operations' own `@http` bindings), with the id written as
/// ONE path segment so an id outside the modelled pattern is refused by that operation's
/// validation instead of addressing a different one.
///
/// `physical_resource_id` is the identity the stack PUBLISHES, which is the ARN for a stream
/// and the update's own id for an OTA update, so the id the call binds is read off it
/// ([`addressed_id`]).
fn resource_uri(kind: Kind, physical_resource_id: &str) -> String {
    let collection = match kind {
        Kind::Stream => "/streams",
        Kind::OtaUpdate => "/otaUpdates",
    };
    format!(
        "{collection}/{}",
        percent_encoded(addressed_id(kind, physical_resource_id))
    )
}

/// The id AWS IoT addresses the resource by, read off the identity the stack publishes for it.
///
/// For an OTA UPDATE the two are the same value. For a STREAM the published identity is the
/// stream's ARN ("Ref returns the stream ARN"), whose resource path is `stream/<streamId>`, so
/// the id is its last segment — a `StreamId` admits no `/` at all (`^[a-zA-Z0-9_-]+$`), so that
/// segment IS the id, and an identity carrying no path is passed through as it came, which the
/// called operation's own validation of its label is what refuses.
///
/// The ONE reading of that direction here, so the create, the update, the delete and the drift
/// read all address the same resource.
fn addressed_id(kind: Kind, physical_resource_id: &str) -> &str {
    match kind {
        Kind::Stream => physical_resource_id
            .rsplit_once('/')
            .map_or(physical_resource_id, |(_, id)| id),
        Kind::OtaUpdate => physical_resource_id,
    }
}

/// Every property the type of `kind` publishes.
fn properties(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Stream => STREAM_PROPERTIES,
        Kind::OtaUpdate => OTA_UPDATE_PROPERTIES,
    }
}

/// The properties of `kind` that travel in the create's BODY: every one it publishes but the id
/// the call binds as its URI label and the tags, which are added by [`insert_tags`].
fn body_properties(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Stream => STREAM_BODY_PROPERTIES,
        Kind::OtaUpdate => OTA_UPDATE_BODY_PROPERTIES,
    }
}

/// The `(attribute, member)` pairs the type of `kind` publishes its values through.
fn attributes(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Stream => STREAM_ATTRIBUTES,
        Kind::OtaUpdate => OTA_UPDATE_ATTRIBUTES,
    }
}

/// The member the read of a resource of `kind` answers its record under.
fn record_member(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => STREAM_INFO_MEMBER,
        Kind::OtaUpdate => OTA_UPDATE_INFO_MEMBER,
    }
}

/// The operation of `kind` that CREATES the resource, as AWS IoT's own model names it.
fn create_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => CREATE_STREAM,
        Kind::OtaUpdate => CREATE_OTA_UPDATE,
    }
}

/// The operation of `kind` that READS one.
fn read_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => DESCRIBE_STREAM,
        Kind::OtaUpdate => GET_OTA_UPDATE,
    }
}

/// The operation of `kind` that DELETES one.
fn delete_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => DELETE_STREAM,
        Kind::OtaUpdate => DELETE_OTA_UPDATE,
    }
}

/// The property a resource of `kind` names its resource with.
fn name_property(kind: Kind) -> &'static str {
    match kind {
        Kind::Stream => STREAM_ID,
        Kind::OtaUpdate => OTA_UPDATE_ID,
    }
}

/// The `(property, member)` pairs a drift read of a resource of `kind` compares.
fn reported_members(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Stream => REPORTED_STREAM_MEMBERS,
        Kind::OtaUpdate => REPORTED_OTA_UPDATE_MEMBERS,
    }
}

/// The attributes `answered` reports, under the names the type publishes them as — and no
/// attribute at all for a member it carries empty or not at all, so the resource keeps the
/// stand-in the naming rules computed rather than an empty value.
fn reported_attributes(
    answered: &Value,
    published: &[(&str, &str)],
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member) in published {
        if let Some(value) = answered
            .get(*member)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            attributes.insert((*attribute).to_string(), value.to_string());
        }
    }
    attributes
}

/// The members of `properties` a declaration states, as the request carries them: each under
/// the API member the property is ([`api_members`]).
fn api_members_of(properties: &Value, carried: &[&str]) -> Map<String, Value> {
    let mut request = Map::new();
    for property in carried {
        let Some(value) = properties.get(*property).filter(|value| !value.is_null()) else {
            continue;
        };
        request.insert(lower_camel(property), declared_member(property, value, 0));
    }
    request
}

/// Add the tags the resource carries to `request`, as both creates' own `tags` list.
///
/// The resource carries the tags its declaration asks for plus the ones CloudFormation gives
/// it — less the keys in AWS's reserved namespace, which this service documents as its own
/// ("Do not use the `aws:` prefix ... it is reserved for AWS use") and which no public call of
/// it writes. Nothing is added for a resource that carries no tags at all.
fn insert_tags(
    request: &mut Map<String, Value>,
    properties: &Value,
    propagated: &[(String, String)],
) {
    let tags = applicable_tags(&tags_of(properties, propagated));
    if tags.is_empty() {
        return;
    }
    request.insert(
        TAGS_MEMBER.to_string(),
        Value::Array(
            tags.into_iter()
                .map(|(key, value)| {
                    let mut tag = Map::new();
                    tag.insert(TAG_MEMBERS.0.to_string(), Value::String(key));
                    tag.insert(TAG_MEMBERS.1.to_string(), Value::String(value));
                    Value::Object(tag)
                })
                .collect(),
        ),
    );
}

/// `declared` as the API takes it: every object key's initial LOWER-cased, recursively
/// ([`super::lower_camel`], this crate's one spelling of that rule), from `depth` levels down.
///
/// A CloudFormation resource type's properties are the API members of the resource it wraps
/// with their initial upper-cased, and both these types wrap their create's whole body — so
/// that one rule carries the entire tree, from a stream's `Files[].S3Location.Key` down through
/// an update's `Files[].CodeSigning.StartSigningJobParameter.Destination.S3Destination.Bucket`.
/// Mapping by the rule rather than by a per-member table is what makes every structure either
/// create models reach the owning service, including the ones no table here was taught.
///
/// Two things it does NOT do: a member whose map keys are the CALLER's
/// ([`CALLER_KEYED_MEMBERS`]) keeps its keys exactly as declared, and a scalar the API models
/// as a number is read as one ([`NUMBER_MEMBERS`]) so a template that wrote it as text still
/// states the value the API takes. Everything else travels as the template wrote it, so the
/// owning service's own validation is what judges it.
///
/// The walk is bounded by [`MAX_PROPERTY_DEPTH`], because the document it walks is a caller's:
/// past that depth the value is carried exactly as written, so nothing of the declaration is
/// dropped.
fn api_members(declared: &Value, depth: usize) -> Value {
    if depth >= MAX_PROPERTY_DEPTH {
        return declared.clone();
    }
    match declared {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(property, value)| {
                    (lower_camel(property), declared_member(property, value, depth))
                })
                .collect(),
        ),
        Value::Array(elements) => Value::Array(
            elements
                .iter()
                .map(|element| api_members(element, depth + 1))
                .collect(),
        ),
        scalar => scalar.clone(),
    }
}

/// One declared member's value as the API takes it: the number it is where the API models one,
/// its own keys where they are the caller's, and otherwise the same mapping applied to whatever
/// it holds.
fn declared_member(property: &str, value: &Value, depth: usize) -> Value {
    if CALLER_KEYED_MEMBERS.contains(&property) {
        return value.clone();
    }
    if NUMBER_MEMBERS.contains(&property) {
        return declared_number(value).unwrap_or_else(|| value.clone());
    }
    api_members(value, depth + 1)
}

/// `reported` as the property vocabulary spells it: the inverse of [`api_members`]'s key-case
/// rule ([`super::upper_camel`]), so the configuration a drift read compares is in the same
/// vocabulary the declaration is.
fn property_document(reported: &Value) -> Value {
    property_members(reported, 0)
}

/// [`property_document`] at depth `depth`, bounded as [`api_members`] is: the document is the
/// owning service's own answer about a resource a caller declared, so its nesting is
/// caller-controlled too.
fn property_members(reported: &Value, depth: usize) -> Value {
    if depth >= MAX_PROPERTY_DEPTH {
        return reported.clone();
    }
    match reported {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(member, value)| {
                    let property = upper_camel(member);
                    let carried = if CALLER_KEYED_MEMBERS.contains(&property.as_str()) {
                        value.clone()
                    } else {
                        property_members(value, depth + 1)
                    };
                    (property, carried)
                })
                .collect(),
        ),
        Value::Array(elements) => Value::Array(
            elements
                .iter()
                .map(|element| property_members(element, depth + 1))
                .collect(),
        ),
        scalar => scalar.clone(),
    }
}

/// A declared number in either spelling a template gives one: JSON's number, or the digits a
/// template spells one as — a value a `Ref` to a `String` parameter always arrives as. `None`
/// is a value that is no number at all, left exactly as written for the owning service to
/// judge, which is what refuses one outside the range it models.
fn declared_number(value: &Value) -> Option<Value> {
    match value {
        Value::Number(_) => Some(value.clone()),
        Value::String(text) => {
            let text = text.trim();
            text.parse::<i64>().map(Value::from).ok().or_else(|| {
                text.parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number)
            })
        }
        _ => None,
    }
}

/// The refusal for a declared property this module does not apply, naming which property it
/// was: refusing is what keeps a resource from being reported as created — or as updated —
/// with less than its declaration asked for.
fn refuse_unapplied_properties(
    properties: &Value,
    resource_type: &str,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {resource_type}"
            ),
        });
    }
    Ok(())
}

/// Call one AWS IoT operation on the REST-JSON wire its model declares, naming the operation
/// so a refusal carries the diagnostic that service's own SDK appends to it.
async fn call_iot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        IOT_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A declared stream reaches `CreateStream` under that call's own member names, all the way
    /// down the file tree — and a file id written as text reaches it as the integer the API
    /// models.
    #[test]
    fn a_declared_stream_is_carried_under_the_api_member_names() {
        let declared = serde_json::json!({
            "Description": "firmware 1.2.3",
            "RoleArn": "arn:aws:iam::000000000000:role/streaming",
            "Files": [
                {"FileId": "0", "S3Location": {"Bucket": "artifacts", "Key": "fw/1.2.3.bin"}},
                {"FileId": 1, "S3Location": {
                    "Bucket": "artifacts",
                    "Key": "fw/1.2.3.sig",
                    "Version": "3",
                }},
            ],
        });
        let carried = Value::Object(api_members_of(&declared, body_properties(Kind::Stream)));
        let expected = serde_json::json!({
            "description": "firmware 1.2.3",
            "roleArn": "arn:aws:iam::000000000000:role/streaming",
            "files": [
                {"fileId": 0, "s3Location": {"bucket": "artifacts", "key": "fw/1.2.3.bin"}},
                {"fileId": 1, "s3Location": {
                    "bucket": "artifacts",
                    "key": "fw/1.2.3.sig",
                    "version": "3",
                }},
            ],
        });
        assert_eq!(
            carried, expected,
            "case \"a full stream declaration\": expected {expected}, got {carried}"
        );
    }

    /// The same for an OTA update, whose tree carries the deepest structures either type
    /// models: every key's initial is lowered, a caller-keyed map keeps its own keys, and each
    /// member the API models as an integer, a long or a double is read as the number it is.
    #[test]
    fn a_declared_ota_update_is_carried_under_the_api_member_names() {
        let declared = serde_json::json!({
            "Description": "push firmware",
            "Targets": ["arn:aws:iot:us-east-1:000000000000:thing/sensor"],
            "Protocols": ["HTTP"],
            "TargetSelection": "SNAPSHOT",
            "RoleArn": "arn:aws:iam::000000000000:role/ota",
            "AdditionalParameters": {"streamId": "fw", "Release.Channel": "beta"},
            "AwsJobPresignedUrlConfig": {"ExpiresInSec": "1800"},
            "AwsJobExecutionsRolloutConfig": {
                "MaximumPerMinute": "10",
                "ExponentialRate": {
                    "BaseRatePerMinute": 1,
                    "IncrementFactor": "1.5",
                    "RateIncreaseCriteria": {"NumberOfNotifiedThings": "5"},
                },
            },
            "AwsJobTimeoutConfig": {"InProgressTimeoutInMinutes": "60"},
            "AwsJobAbortConfig": {"AbortCriteriaList": [{
                "FailureType": "FAILED",
                "Action": "CANCEL",
                "ThresholdPercentage": "10.5",
                "MinNumberOfExecutedThings": "5",
            }]},
            "Files": [{
                "FileName": "firmware.bin",
                "FileType": "1",
                "FileVersion": "1.2.3",
                "Attributes": {"Board": "v2", "region.code": "eu"},
                "FileLocation": {"Stream": {"StreamId": "fw", "FileId": "0"}},
                "CodeSigning": {"CustomCodeSigning": {
                    "Signature": {"InlineDocument": "c2ln"},
                    "HashAlgorithm": "SHA256",
                }},
            }],
        });
        let carried = Value::Object(api_members_of(&declared, body_properties(Kind::OtaUpdate)));
        let expected = serde_json::json!({
            "description": "push firmware",
            "targets": ["arn:aws:iot:us-east-1:000000000000:thing/sensor"],
            "protocols": ["HTTP"],
            "targetSelection": "SNAPSHOT",
            "roleArn": "arn:aws:iam::000000000000:role/ota",
            "additionalParameters": {"streamId": "fw", "Release.Channel": "beta"},
            "awsJobPresignedUrlConfig": {"expiresInSec": 1800},
            "awsJobExecutionsRolloutConfig": {
                "maximumPerMinute": 10,
                "exponentialRate": {
                    "baseRatePerMinute": 1,
                    "incrementFactor": 1.5,
                    "rateIncreaseCriteria": {"numberOfNotifiedThings": 5},
                },
            },
            "awsJobTimeoutConfig": {"inProgressTimeoutInMinutes": 60},
            "awsJobAbortConfig": {"abortCriteriaList": [{
                "failureType": "FAILED",
                "action": "CANCEL",
                "thresholdPercentage": 10.5,
                "minNumberOfExecutedThings": 5,
            }]},
            "files": [{
                "fileName": "firmware.bin",
                "fileType": 1,
                "fileVersion": "1.2.3",
                "attributes": {"Board": "v2", "region.code": "eu"},
                "fileLocation": {"stream": {"streamId": "fw", "fileId": 0}},
                "codeSigning": {"customCodeSigning": {
                    "signature": {"inlineDocument": "c2ln"},
                    "hashAlgorithm": "SHA256",
                }},
            }],
        });
        assert_eq!(
            carried, expected,
            "case \"a full OTA update declaration\": expected {expected}, got {carried}"
        );
    }

    /// The two halves of the key-case rule are inverses, so the configuration a drift read
    /// reports is in the vocabulary the declaration is written in — the caller's own map keys
    /// included.
    #[test]
    fn the_reported_record_maps_back_onto_the_property_vocabulary() {
        let cases: &[(&str, Value, Value)] = &[
            (
                "a reported stream file",
                serde_json::json!({
                    "description": "firmware",
                    "files": [{"fileId": 0, "s3Location": {"bucket": "b", "key": "k"}}],
                }),
                serde_json::json!({
                    "Description": "firmware",
                    "Files": [{"FileId": 0, "S3Location": {"Bucket": "b", "Key": "k"}}],
                }),
            ),
            (
                "a reported caller-keyed map",
                serde_json::json!({"additionalParameters": {"Release.Channel": "beta"}}),
                serde_json::json!({"AdditionalParameters": {"Release.Channel": "beta"}}),
            ),
        ];
        for (case, reported, expected) in cases {
            let properties = property_document(reported);
            assert_eq!(
                properties, *expected,
                "case {case:?}: expected {expected}, got {properties}"
            );
            let back = api_members(&properties, 0);
            assert_eq!(
                back, *reported,
                "case {case:?}: expected a round trip to {reported}, got {back}"
            );
        }
    }

    /// Each type's URI is the model's own binding with the id as ONE path segment, so an id
    /// carrying a character that is structure in a URI cannot address another operation — and
    /// a STREAM's id is read back out of the ARN the stack publishes for it.
    #[test]
    fn the_uri_carries_the_id_as_one_segment() {
        let cases: &[(&str, Kind, &str, &str)] = &[
            (
                "a stream addressed by its published ARN",
                Kind::Stream,
                "arn:aws:iot:us-east-1:000000000000:stream/firmware",
                "/streams/firmware",
            ),
            (
                "a stream identity carrying no resource path",
                Kind::Stream,
                "firmware",
                "/streams/firmware",
            ),
            (
                "a stream id with a character that is URI structure",
                Kind::Stream,
                "arn:aws:iot:us-east-1:000000000000:stream/a?b",
                "/streams/a%3Fb",
            ),
            (
                "an ordinary update id",
                Kind::OtaUpdate,
                "release-1",
                "/otaUpdates/release-1",
            ),
            (
                "an update id with a slash",
                Kind::OtaUpdate,
                "a/b",
                "/otaUpdates/a%2Fb",
            ),
        ];
        for (case, kind, id, expected) in cases {
            let actual = resource_uri(*kind, id);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the URI {expected:?}, got {actual:?}"
            );
        }
    }

    /// A property no call here applies is refused, naming it; every property either type
    /// publishes is accepted.
    #[test]
    fn an_unapplied_property_is_refused() {
        let cases: &[(&str, Kind, &str)] = &[
            ("the stream", Kind::Stream, IOT_STREAM),
            ("the OTA update", Kind::OtaUpdate, IOT_OTA_UPDATE),
        ];
        for (case, kind, resource_type) in cases {
            let declared = Value::Object(
                properties(*kind)
                    .iter()
                    .map(|property| ((*property).to_string(), Value::Null))
                    .collect(),
            );
            assert!(
                refuse_unapplied_properties(&declared, resource_type, properties(*kind)).is_ok(),
                "case {case:?}: expected every published property to be applied, got a refusal"
            );
            let unknown = serde_json::json!({"Unheard": 1});
            let refusal = refuse_unapplied_properties(&unknown, resource_type, properties(*kind))
                .expect_err("expected a refusal of a property no call carries");
            assert!(
                refusal.message.contains("Unheard"),
                "case {case:?}: expected the refusal to name the property, got {:?}",
                refusal.message
            );
        }
    }
}
