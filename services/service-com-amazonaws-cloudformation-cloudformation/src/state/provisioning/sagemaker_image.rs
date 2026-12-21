// SPDX-License-Identifier: CC0-1.0

//! `AWS::SageMaker::Image`: the custom SageMaker AI image a stack declares, created in that
//! control plane itself.
//!
//! This is the per-type half of provisioning for one resource type, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::sagemaker_studio`] for the reason that module records — the
//! catalogue file is far past the length a change to this repository may touch — and is reached
//! through the same seam ([`super::Owner`]).
//!
//! ## Why the image is really created
//!
//! An image is the resource every later SageMaker call about it resolves: `DescribeImage`,
//! `UpdateImage` and `DeleteImage` take its `ImageName`, a version of it is created with
//! `CreateImageVersion` under that same name, and an app image configuration and a Studio app
//! are launched against it. So a stack that reported an image created while nothing created it
//! publishes — through `Ref`, through an output, through another resource's property — a handle
//! every one of those calls refuses, and the stack's own deletion has nothing to delete.
//! Creating it in the service that owns it is what makes the identifier the stack publishes one
//! that service answers for.
//!
//! ## What the image's IDENTITY is
//!
//! The identifier CloudFormation tracks the resource by — its physical resource id, which is
//! what its `Ref` returns — is the image's ARN, and the one `Fn::GetAtt` attribute the type
//! publishes carries that same ARN (`ImageArn`). The NAME is what every SageMaker call on the
//! image takes, so it is read back out of that ARN ([`addressed_name`]); the ARN itself is built
//! in the one place the whole family builds one
//! ([`crate::state::provisioner::sagemaker_resources::sagemaker_resource_arn`]), so the
//! identifier the return-value catalogue computes before the create and the one these arms
//! address the image by cannot drift apart.
//!
//! ## What the declaration is
//!
//! The type's properties are NOT the create's own members: `CreateImage` takes `ImageName`,
//! `RoleArn`, `Description`, `DisplayName` and `Tags`
//! (`smithy_query(query="operation",operation="CreateImage")`), which the type publishes as
//! `ImageName`, `ImageRoleArn`, `ImageDescription`, `ImageDisplayName` and `Tags` — the
//! documented correspondence between the type's property names and that API's, member by
//! member ([`CREATE_MEMBERS`]). A declared property outside that catalogue is REFUSED
//! ([`refuse_unapplied_properties`]) rather than dropped: an image reported created with less
//! than its declaration asked for is the shallow success this arm exists to avoid.
//!
//! The create takes a `Tags` list, so the image carries the tags CloudFormation gives it beside
//! the declared ones, as the `[{Key, Value}]` list that service's own `Tag` shape spells.
//!
//! ## What the stack waits for, what it changes and what it deletes
//!
//! A new image does not exist usably when `CreateImage` answers: that service reports it
//! `CREATING` and builds it under the role the declaration named, so the resource's creation is
//! held open until SageMaker reports it `CREATED` ([`readiness`]) — and an image that service
//! settles into `CREATE_FAILED` fails the resource with the `FailureReason` it gave, which is
//! how the refusal of a role that account holds nothing under reaches the stack and rolls it
//! back.
//!
//! `UpdateImage` applies the three properties an image that exists can take anew — its
//! description, its display name and the role it is built under — and that call is also what
//! takes a property a revised declaration no longer states away ([`update`]). The image's own
//! NAME is not among them: it is this resource's name property, so a revision that restates it
//! replaces the resource. `DeleteImage` removes the image and every version of it, which is
//! what the stack's own deletion asks for.

use serde_json::{Map, Value};

use super::{
    call_json_rpc, key_value_tag_list, storable_tags, Created, Readiness, Refusal, Removal,
    AWS_JSON_1_1,
};
use crate::state::provisioner::sagemaker_resources::sagemaker_resource_arn;
use crate::state::provisioner::{arn_resource, SAGEMAKER_SIGNING_NAME, SAGEMAKER_TARGET_PREFIX};
use crate::state::StoredResource;

/// The resource type this module provisions.
///
/// Visible to the rest of this service's state because more than one module answers about it:
/// the resource-type registry catalogues it, the return-value rules publish what its `Ref` and
/// its one attribute answer, and the model validation names the properties it requires.
pub(in crate::state) const SAGEMAKER_IMAGE: &str = "AWS::SageMaker::Image";

/// The segment an image's ARN carries before its name
/// (`arn:aws:sagemaker:<region>:<account>:image/<name>`), which is the resource portion
/// SageMaker's own `ImageArn` is patterned with
/// (`smithy_query(query="shape",shape="ImageArn")`: `…:image/[a-zA-Z0-9]([-.]?[a-zA-Z0-9])*$`).
pub(in crate::state) const IMAGE_ARN_SEGMENT: &str = "image/";

/// The one `Fn::GetAtt` attribute the type publishes: the ARN of the image, which is also what
/// its `Ref` returns.
pub(in crate::state) const IMAGE_ARN_ATTRIBUTE: &str = "ImageArn";

/// The operations this module asks for, by name — stated rather than spelled at each call so the
/// target a refused resource reports and the request that was made cannot drift apart.
const CREATE_IMAGE: &str = "CreateImage";
const DESCRIBE_IMAGE: &str = "DescribeImage";
const UPDATE_IMAGE: &str = "UpdateImage";
const DELETE_IMAGE: &str = "DeleteImage";

/// The error code SageMaker answers for an image it does not hold: the modelled
/// `ResourceNotFound` of the read, the update and the delete
/// (`smithy_query(query="operation",operation="DescribeImage,UpdateImage,DeleteImage")`), which
/// is what says a delete has nothing left to remove and what a drift read reads as the resource
/// being gone.
const NOT_FOUND: &str = "ResourceNotFound";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one the catalogue's arms use for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a create that answered 2xx without the identifier it minted is reported under.
const UNIDENTIFIED_FAILURE: &str = "InternalFailure";

/// The status SageMaker serves a usable image in, the statuses a wait brings one out of, and the
/// member a description reports it in (`smithy_query(query="shape",shape="ImageStatus")` gives
/// the whole set: `CREATING`, `CREATED`, `CREATE_FAILED`, `UPDATING`, `UPDATE_FAILED`,
/// `DELETING`, `DELETE_FAILED`).
const CREATED: &str = "CREATED";
const COMING_UP: &[&str] = &["CREATING", "UPDATING"];
const IMAGE_STATUS: &str = "ImageStatus";

/// The member a description reports the reason an image it could not bring up carries.
const FAILURE_REASON: &str = "FailureReason";

/// The members `CreateImage`, `DescribeImage` and `UpdateImage` spell the image's name, the role
/// it is built under, its description and its display name with.
const IMAGE_NAME_MEMBER: &str = "ImageName";
const ROLE_ARN_MEMBER: &str = "RoleArn";
const DESCRIPTION_MEMBER: &str = "Description";
const DISPLAY_NAME_MEMBER: &str = "DisplayName";

/// The member `UpdateImage` takes the properties to leave the image with NO value for
/// (`ImageDeleteProperty`, whose pattern admits `Description` and `DisplayName` alone), which is
/// how a revision that stops stating one of them is applied.
const DELETE_PROPERTIES_MEMBER: &str = "DeleteProperties";

/// The property the declaration carries the tag list in.
const TAGS_PROPERTY: &str = "Tags";

/// Every property the type publishes that is a member of the owning calls, paired with the
/// member that call spells it: the image's name, the role it is built under, its description and
/// its display name.
///
/// Source: AWS's CloudFormation resource reference for `AWS::SageMaker::Image`, read against
/// `CreateImage`'s own member list
/// (`smithy_query(query="operation",operation="CreateImage")`). The pairs are the documented
/// correspondence between the type's property names and that API's, which is also what the
/// update applies ([`update`]) — `UpdateImage` takes the last three of them.
const CREATE_MEMBERS: &[(&str, &str)] = &[
    (IMAGE_NAME_MEMBER, IMAGE_NAME_MEMBER),
    ("ImageRoleArn", ROLE_ARN_MEMBER),
    ("ImageDescription", DESCRIPTION_MEMBER),
    ("ImageDisplayName", DISPLAY_NAME_MEMBER),
];

/// The properties of an image that exists can take ANEW, paired with the member `UpdateImage`
/// spells each: its description, its display name and the role it is built under. The image's
/// own name is absent because it is the resource's name property, so a revision restating it
/// replaces the resource rather than reaching the update.
const UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("ImageDescription", DESCRIPTION_MEMBER),
    ("ImageDisplayName", DISPLAY_NAME_MEMBER),
    ("ImageRoleArn", ROLE_ARN_MEMBER),
];

/// The properties `UpdateImage` can leave the image with NO value for, which are the two its
/// `DeleteProperties` admits: a revision that stops stating one of them is applied by naming it
/// there rather than by leaving the old value in force.
const DELETABLE_MEMBERS: &[&str] = &[DESCRIPTION_MEMBER, DISPLAY_NAME_MEMBER];

/// Every property the type publishes, for the one check that refuses a declared property no call
/// this module makes carries: the four above and the tag list.
fn published_properties() -> impl Iterator<Item = &'static str> {
    CREATE_MEMBERS
        .iter()
        .map(|(property, _)| *property)
        .chain([TAGS_PROPERTY])
}

/// Create the image the declaration asks for, in Amazon SageMaker AI itself — so a client that
/// deployed the stack reads it back with that service's own `DescribeImage` and the identifier
/// the stack publishes is the ARN that service answers for.
///
/// `Err` is that service's own refusal — a name the account already holds a different image
/// under, the image quota — which is what the resource fails with, and what rolls the stack
/// back.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type)?;
    let mut request = declared_members(&resource.properties, CREATE_MEMBERS);
    let tags = storable_tags(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_PROPERTY.to_string(), key_value_tag_list(&tags));
    }
    // The name the create is made under is CloudFormation's: the declared `ImageName` where the
    // template states one, and otherwise the name inside the identifier the naming rules
    // computed for the resource — which is the identity it carries until SageMaker answers with
    // the ARN it minted.
    let name = text_member(&resource.properties, IMAGE_NAME_MEMBER)
        .unwrap_or_else(|| addressed_name(&resource.physical_resource_id));
    request.insert(IMAGE_NAME_MEMBER.to_string(), Value::String(name));
    let answered = call(ctx, region, CREATE_IMAGE, &Value::Object(request)).await?;
    let arn = answered_member(&answered, IMAGE_ARN_ATTRIBUTE, CREATE_IMAGE)?;
    Ok(Created {
        // "Ref returns the image ARN", and the one attribute the type publishes carries that
        // same ARN, so the identity and the attribute are the string that service answered.
        physical_resource_id: Some(arn.clone()),
        attributes: crate::state::template::arn_attributes(&resource.resource_type, &arn)
            .into_iter()
            .collect(),
    })
}

/// Whether SageMaker reports the created image ready.
///
/// `CreateImage` answers the image `CREATING` — that service builds it under the role the
/// declaration named, and no version of it can be created and no app launched on it in that
/// status — so this asks rather than assumes: `CREATED` is ready, the statuses a new image comes
/// out of are a wait ([`COMING_UP`]), and every other status is one no wait brings it out of,
/// which fails the resource with the reason that service gives.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(described) = describe(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "SageMaker holds no image {physical_resource_id}"
        )));
    };
    let status = text_member(&described, IMAGE_STATUS).unwrap_or_default();
    if status == CREATED {
        return Ok(Readiness::Ready);
    }
    if COMING_UP.contains(&status.as_str()) {
        return Ok(Readiness::Pending(status));
    }
    // The image is in a status no wait brings it out of. What that service says about it is the
    // account of why, where it gives one.
    Ok(Readiness::Failed(
        text_member(&described, FAILURE_REASON).unwrap_or_else(|| {
            format!("SageMaker reports the image {physical_resource_id} in status {status}")
        }),
    ))
}

/// Apply a changed declaration to the image that exists.
///
/// `UpdateImage` takes the three members an image can take anew, and a property the revision no
/// longer states is taken AWAY through that same call's `DeleteProperties` rather than left in
/// force: what the deployment reports applied is what the image then holds.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type)?;
    let mut request = declared_members(declared, UPDATE_MEMBERS);
    let removed: Vec<Value> = DELETABLE_MEMBERS
        .iter()
        .filter(|member| !request.contains_key(**member))
        .map(|member| Value::String((*member).to_string()))
        .collect();
    if !removed.is_empty() {
        request.insert(DELETE_PROPERTIES_MEMBER.to_string(), Value::Array(removed));
    }
    request.insert(
        IMAGE_NAME_MEMBER.to_string(),
        Value::String(addressed_name(&resource.physical_resource_id)),
    );
    call(ctx, region, UPDATE_IMAGE, &Value::Object(request)).await?;
    // The image keeps the identity it was created with: the update changes what it holds, never
    // the ARN that addresses it.
    Ok(Some(Created::default()))
}

/// Whether SageMaker has finished removing a deleted image.
///
/// `DeleteImage` releases the image and every version of it, so the removal is finished once
/// that service no longer holds it — and an image it still reports (one it is `DELETING`) is a
/// removal still on its way.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some(described) = describe(ctx, region, physical_resource_id).await? else {
        return Ok(Removal::Gone);
    };
    Ok(Removal::Pending(
        text_member(&described, IMAGE_STATUS).unwrap_or_default(),
    ))
}

/// Delete the image a stack created, addressed by the name inside the ARN it publishes.
///
/// An image SageMaker no longer holds is already in the state the delete asks for, judged on the
/// CODE that call answers for one it cannot find and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = addressed(&resource.physical_resource_id);
    match call(ctx, region, DELETE_IMAGE, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The image's configuration as SageMaker reports it, for drift detection.
///
/// `DescribeImage` answers the create's own members, so the answer is read back into the
/// property vocabulary the declaration states them in ([`CREATE_MEMBERS`]). An image that
/// service no longer holds was deleted, which is what `None` says
/// ([`super::ActualConfiguration::read`]).
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(described) = describe(ctx, region, &resource.physical_resource_id).await? else {
        return Ok(None);
    };
    let mut configuration = Map::new();
    for (property, member) in CREATE_MEMBERS {
        if let Some(value) = described.get(*member).filter(|value| !value.is_null()) {
            configuration.insert((*property).to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(configuration)))
}

/// The NAME the image `physical_resource_id` is addressed by: the segment its own ARN carries
/// past `image/`.
///
/// The read side of the ARN the whole family builds in one place
/// ([`sagemaker_resource_arn`]), and the ONE place these arms turn the resource's identity back
/// into the name SageMaker's own calls take — `DescribeImage`, `UpdateImage` and `DeleteImage`
/// each take an `ImageName` — so no two of them can read one differently.
///
/// An identifier that is NOT such an ARN names itself: a record whose identity the stack holds
/// in another form is still asked about under the name it carries, so what the stack reports is
/// SageMaker's own answer about that name rather than an empty request built here.
fn addressed_name(physical_resource_id: &str) -> String {
    arn_resource(physical_resource_id)
        .and_then(|resource| resource.strip_prefix(IMAGE_ARN_SEGMENT))
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .unwrap_or(physical_resource_id)
        .to_string()
}

/// The request that addresses the ONE image `physical_resource_id` identifies.
fn addressed(physical_resource_id: &str) -> Value {
    serde_json::json!({ IMAGE_NAME_MEMBER: addressed_name(physical_resource_id) })
}

/// The ARN of the image `name` in `region`, under the one account id this emulator mints: the
/// identity this type's `Ref` returns, built where the whole SageMaker family's ARNs are built.
pub(in crate::state) fn image_arn(region: &str, name: &str) -> String {
    sagemaker_resource_arn(region, IMAGE_ARN_SEGMENT, name)
}

/// The image as SageMaker's own read of it reports it, or `None` for one that service no longer
/// holds.
async fn describe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call(
        ctx,
        region,
        DESCRIBE_IMAGE,
        &addressed(physical_resource_id),
    )
    .await
    {
        Ok(described) => Ok(Some(described)),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// One call to Amazon SageMaker AI on the awsJson1_1 wire its model declares.
///
/// The wire identity is the catalogue's own reading of it ([`SAGEMAKER_SIGNING_NAME`], that
/// model's `sigv4Name` and service shape), shared with every arm that calls the same control
/// plane, so the two cannot drift apart.
///
/// The refusal travels exactly as that service worded it: SageMaker's resource providers report
/// its own message ([`super::Owner::handler_message`]), so nothing is added around it here.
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

/// The members of `members` a declaration states, each under the name the owning call spells it:
/// the property and the member are a documented pair, so the value goes through as the template
/// wrote it and that service's own validation judges what it would judge for a client's own
/// call. A property declared as `null` states no value at all, so it is left out rather than
/// sent as a null member.
fn declared_members(properties: &Value, members: &[(&str, &str)]) -> Map<String, Value> {
    let mut request = Map::new();
    for (property, member) in members {
        if let Some(value) = properties.get(*property).filter(|value| !value.is_null()) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    request
}

/// One text member of a document, or `None` where it carries none: a property a declaration
/// states, and a member an answer reports, are read the same way — the member has to be there
/// and carry characters to be a value at all.
fn text_member(document: &Value, member: &str) -> Option<String> {
    document
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The member SageMaker answered the create with, which is the handle a client addresses the
/// image by.
///
/// An answer carrying none would leave no handle a client could call that service with and
/// nothing for the stack to publish, so it is a failed create rather than a created resource.
fn answered_member(answered: &Value, member: &str, operation: &str) -> Result<String, Refusal> {
    text_member(answered, member).ok_or_else(|| Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("SageMaker answered {operation} without a {member}"),
    })
}

/// The refusal for a declared property this module does not apply, naming which property it was:
/// refusing is what keeps a resource from being reported as created with less than its
/// declaration asked for.
fn refuse_unapplied_properties(properties: &Value, resource_type: &str) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    let unapplied = properties
        .keys()
        .map(String::as_str)
        .find(|property| !published_properties().any(|published| published == *property));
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

    /// RULE: the NAME every SageMaker call on an image takes is the segment its own ARN carries
    /// past `image/`, and an identifier that is not such an ARN names itself.
    ///
    /// The rows differ along what the rule generalises over: the Region and the account the ARN
    /// is built for, the shape of the name inside it, and the forms that are no image ARN at all.
    #[test]
    fn an_images_name_is_read_out_of_its_arn() {
        // An ARN of ANOTHER resource of the same service is no image ARN, so it names itself:
        // the expectation is the identifier it was given, whatever account this emulator mints.
        let another_resource = sagemaker_resource_arn("us-west-2", "model/", "a-model");
        let rows = [
            (
                "an image ARN",
                image_arn("us-west-2", "studio-base-image"),
                "studio-base-image".to_string(),
            ),
            (
                "an image ARN in another Region, with a dotted name",
                image_arn("eu-west-1", "team.image.1"),
                "team.image.1".to_string(),
            ),
            (
                "an ARN of another resource of the same service",
                another_resource.clone(),
                another_resource,
            ),
            ("a bare name", "an-image".to_string(), "an-image".to_string()),
        ];
        for (case, identifier, expected) in rows {
            let actual = addressed_name(&identifier);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every property the type publishes reaches the owning call under the member that
    /// call spells it, and a declared property no call of this module carries is refused, naming
    /// it.
    #[test]
    fn each_published_property_reaches_its_own_member() {
        let declared = serde_json::json!({
            "ImageName": "studio-base-image",
            "ImageRoleArn": "arn:aws:iam::000000000000:role/service-role/ImageRole",
            "ImageDescription": "the team's base image",
            "ImageDisplayName": "Base image",
        });
        let request = declared_members(&declared, CREATE_MEMBERS);
        for (property, member) in CREATE_MEMBERS {
            let actual = request.get(*member).and_then(Value::as_str);
            let expected = declared.get(*property).and_then(Value::as_str);
            assert_eq!(
                actual, expected,
                "case {property:?}: expected {expected:?} under {member:?}, got {actual:?}"
            );
        }
        let accepted = refuse_unapplied_properties(&declared, SAGEMAKER_IMAGE);
        assert!(
            accepted.is_ok(),
            "case \"every published property\": expected acceptance, got {accepted:?}"
        );
        for property in ["NotAProperty", "RoleArn", "Description"] {
            let mut unpublished = declared.clone();
            unpublished[property] = Value::String("x".to_string());
            let refused = refuse_unapplied_properties(&unpublished, SAGEMAKER_IMAGE)
                .expect_err("an unpublished property is refused");
            assert!(
                refused.message.contains(property),
                "case {property:?}: expected the refusal to name it, got {refused:?}"
            );
        }
    }
}
