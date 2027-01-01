// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS DEADLINE CLOUD's usage-based licensing plane: the
//! licence endpoint an `AWS::Deadline::LicenseEndpoint` declares and the metered product an
//! `AWS::Deadline::MeteredProduct` declares. One file of [`super`]'s per-type arms, dispatched
//! to by its `Provisioner`.
//!
//! ## Why the resources are really created
//!
//! `CreateLicenseEndpoint` takes the VPC, the subnets and the security groups the endpoint is
//! placed in together with its tags, and answers the `licenseEndpointId` that service MINTED
//! (`^le-[0-9a-f]{32}$`), with the `license-endpoint/<id>` ARN built around it. That ARN is what
//! this type's `Ref` returns and what its own `Arn` attribute carries, so it is the resource's
//! physical id and [`super::super::template::identity_is_service_assigned`] names the type; the
//! id inside it is the `licenseEndpointId` every later call on an endpoint binds as its URI label
//! ([`license_endpoint_id_of`]) — `GetLicenseEndpoint`, `DeleteLicenseEndpoint` and the whole
//! metered-product surface. A stack that reported the endpoint created while nothing created it
//! would publish an ARN resolving to nothing: no endpoint to read, no DNS name to dial and no
//! product to meter against it.
//!
//! A metered product is the binding of ONE published product to ONE licence endpoint:
//! `PutMeteredProduct` binds the pair as its two URI labels and `DeleteMeteredProduct` unbinds
//! it, neither taking nor minting an identifier of its own. So the type's primary identifier is
//! that pair ([`super::super::template::composite_identity_properties`]), which the deployment
//! composes out of the declaration once the endpoint's own id has been re-pointed at what the
//! create answered.
//!
//! ## The properties
//!
//! That service speaks `restJson1` with lower-camel members, so each property of either type is
//! the member of the same name with a lower-cased initial
//! (`smithy_query(operation="CreateLicenseEndpoint,PutMeteredProduct")`):
//! [`LICENSE_ENDPOINT_PROPERTIES`] and [`METERED_PRODUCT_PROPERTIES`]. The endpoint's `Tags`
//! travel as the `Tags` MAP that create's own member takes ([`tags_of`], [`tags_as_map`]); the
//! metered product's two properties are the labels of its own URI and travel in the path rather
//! than in a body, that call carrying none at all.
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): an endpoint reported created without the subnets its
//! declaration asked for is the shallow success these arms exist to avoid.
//!
//! ## What the resources publish
//!
//! The endpoint publishes the ARN that service holds it under, the DNS name it announces the
//! licence plane at, the id it minted and the status and status message it reports — all read
//! off its own `GetLicenseEndpoint` ([`LICENSE_ENDPOINT_ATTRIBUTES`]) rather than computed here.
//! The metered product publishes the family, the vendor and the port that service publishes for
//! the product ([`METERED_PRODUCT_ATTRIBUTES`]), read off its own `ListMeteredProducts`.
//!
//! ## When the endpoint is finished
//!
//! `CreateLicenseEndpoint` answers an endpoint in the non-terminal `CREATE_IN_PROGRESS`
//! (`LicenseEndpointStatus`), in which it serves no licence, so the resource is held open until
//! that service reports it [`LICENSE_ENDPOINT_READY`] ([`license_endpoint_readiness`]) and the
//! values the type publishes are read off the endpoint again once it is
//! ([`license_endpoint_ready_attributes`]). The delete is the mirror: it leaves the endpoint
//! `DELETE_IN_PROGRESS` and that service goes on reporting it until the removal is through
//! ([`license_endpoint_removal`]), which is what keeps a teardown from deleting the VPC the
//! endpoint still sits in.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a product id
//! its published catalogue holds no row for is refused BY it, as is a licence endpoint this
//! account does not hold and an account already at its endpoint quota. Each of those refusals
//! is what fails the resource and rolls the stack back, which is what a client calling that
//! service directly would see.

use super::*;

// The one wording of what a provider reports for a resource that did not reach the state its
// owning service serves it from, held beside the wait it ends ([`super::lifecycle_progress`])
// so no arm words that report differently.
use super::lifecycle_progress::unstabilised_reason;

/// The `AWS::<cloudFormationName>::<Resource>` types of AWS Deadline Cloud's licensing plane,
/// as the "AWS resource and property types reference" publishes them (that model's own
/// `awsService.cloudFormationName` is `Deadline`).
pub(crate) const DEADLINE_LICENSE_ENDPOINT: &str = "AWS::Deadline::LicenseEndpoint";
pub(crate) const DEADLINE_METERED_PRODUCT: &str = "AWS::Deadline::MeteredProduct";

/// Which of the two a declaration is, carried by the one `Provisioner` variant these arms are
/// reached through so the two share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Deadline::LicenseEndpoint` — the licence endpoint itself.
    LicenseEndpoint,
    /// `AWS::Deadline::MeteredProduct` — one published product that endpoint meters.
    MeteredProduct,
}

/// Which of the two a resource type names, or `None` for a type this family holds no arm for.
pub(crate) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        DEADLINE_LICENSE_ENDPOINT => Some(Resource::LicenseEndpoint),
        DEADLINE_METERED_PRODUCT => Some(Resource::MeteredProduct),
        _ => None,
    }
}

/// AWS Deadline Cloud's signing name, from its model (`sigv4Name: deadline`, which is also its
/// `awsService.arnNamespace`), and it speaks `restJson1` — so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
pub(crate) const DEADLINE_SIGNING_NAME: &str = "deadline";

/// The collection `CreateLicenseEndpoint` is bound to (`POST /2023-10-12/license-endpoints`).
/// ONE endpoint is addressed under it by the id that service minted
/// (`GET`/`DELETE /2023-10-12/license-endpoints/{licenseEndpointId}`), and its metered products
/// under that endpoint's own sub-collection.
const LICENSE_ENDPOINTS_URI: &str = "/2023-10-12/license-endpoints";
const METERED_PRODUCTS_SEGMENT: &str = "metered-products";

/// The operations these arms call, as that service's own model names them.
const CREATE_LICENSE_ENDPOINT: &str = "CreateLicenseEndpoint";
const GET_LICENSE_ENDPOINT: &str = "GetLicenseEndpoint";
const DELETE_LICENSE_ENDPOINT: &str = "DeleteLicenseEndpoint";
const PUT_METERED_PRODUCT: &str = "PutMeteredProduct";
const DELETE_METERED_PRODUCT: &str = "DeleteMeteredProduct";
const LIST_METERED_PRODUCTS: &str = "ListMeteredProducts";

/// The error code AWS Deadline Cloud answers for a resource it does not hold — the modelled 404
/// of every call these arms make — judged on the CODE and never on a message, which carries the
/// request's own ids.
const DEADLINE_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Every property an `AWS::Deadline::LicenseEndpoint` publishes, which is what a declaration
/// may state: the VPC the endpoint is placed in, its subnets, its security groups and its tags —
/// `CreateLicenseEndpoint`'s own members spelled with an upper-case initial
/// (`smithy_query(query="operation", operation="CreateLicenseEndpoint")`).
const LICENSE_ENDPOINT_PROPERTIES: &[&str] =
    &["SecurityGroupIds", "SubnetIds", TAGS_PROPERTY, "VpcId"];

/// The properties of that type which ARE members of the create, as `(property, member)`: the
/// member is the property with a lower-cased initial, which is how that model spells it.
const LICENSE_ENDPOINT_MEMBERS: &[(&str, &str)] = &[
    ("SecurityGroupIds", "securityGroupIds"),
    ("SubnetIds", "subnetIds"),
    ("VpcId", "vpcId"),
];

/// The property either type publishes its tag set as, and the member `CreateLicenseEndpoint`
/// takes one as — a MAP of tag key to value (`Tags`).
const TAGS_PROPERTY: &str = "Tags";
const TAGS_MEMBER: &str = "tags";

/// The member `CreateLicenseEndpoint` answers the id it minted in, which is also the label every
/// later call on one endpoint binds.
const LICENSE_ENDPOINT_ID_MEMBER: &str = "licenseEndpointId";

/// The attribute NAMES an [`DEADLINE_LICENSE_ENDPOINT`] publishes, in the SORTED order a
/// resource's own attribute map holds them in — what the stand-in table reads
/// ([`super::template::published_attribute_names`]).
///
/// Source: the type's own "Return values" section — the ARN that service holds the endpoint
/// under, the DNS name it announces the licence plane at, the id it minted, and the status and
/// status message it reports for the endpoint. Every one of them is a value only that service
/// produces, so each reaches the resource off its own `GetLicenseEndpoint`.
pub(crate) const LICENSE_ENDPOINT_ATTRIBUTE_NAMES: &[&str] = &[
    LICENSE_ENDPOINT_ARN_ATTRIBUTE,
    "DnsName",
    LICENSE_ENDPOINT_ID_ATTRIBUTE,
    "Status",
    "StatusMessage",
];

/// The attribute that carries the endpoint's ARN, and the one that carries the id that service
/// minted — the value this type's `Ref` returns.
pub(crate) const LICENSE_ENDPOINT_ARN_ATTRIBUTE: &str = "Arn";
pub(crate) const LICENSE_ENDPOINT_ID_ATTRIBUTE: &str = "LicenseEndpointId";

/// The attributes above as `(attribute, member of that service's own report)`: each member is
/// the attribute with a lower-cased initial, which is how `GetLicenseEndpointResponse` spells
/// it.
const LICENSE_ENDPOINT_ATTRIBUTES: &[(&str, &str)] = &[
    (LICENSE_ENDPOINT_ARN_ATTRIBUTE, "arn"),
    ("DnsName", "dnsName"),
    (LICENSE_ENDPOINT_ID_ATTRIBUTE, LICENSE_ENDPOINT_ID_MEMBER),
    ("Status", "status"),
    ("StatusMessage", "statusMessage"),
];

/// The SCALAR properties `GetLicenseEndpoint` reports back under the names the type declares
/// them as, for drift detection. The subnets, the security groups and the tags are LISTS and a
/// MAP on the wire, so they are left out rather than compared against a flattened reading of
/// themselves ([`super::drift`] documents that position).
const LICENSE_ENDPOINT_REPORTED_PROPERTIES: &[(&str, &str)] = &[("VpcId", "vpcId")];

/// The `LicenseEndpointStatus` members these arms branch on, as that enum spells them
/// (`smithy_query(query="shape", shape="LicenseEndpointStatus")`: `CREATE_IN_PROGRESS`,
/// `DELETE_IN_PROGRESS`, `READY`, `NOT_READY`): the status a create leaves the endpoint in, the
/// one it reaches when it serves licences, and the one a delete leaves it in.
const LICENSE_ENDPOINT_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
const LICENSE_ENDPOINT_READY: &str = "READY";
const LICENSE_ENDPOINT_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// Every property an `AWS::Deadline::MeteredProduct` publishes: the licence endpoint the product
/// is metered against and the product itself — the two labels `PutMeteredProduct` binds
/// (`smithy_query(query="operation", operation="PutMeteredProduct")`).
const METERED_PRODUCT_PROPERTIES: &[&str] = &[LICENSE_ENDPOINT_ID_PROPERTY, PRODUCT_ID_PROPERTY];

/// Those two properties by name, read by the arms and by the identity built out of them, so the
/// two cannot spell them differently.
pub(crate) const LICENSE_ENDPOINT_ID_PROPERTY: &str = "LicenseEndpointId";
pub(crate) const PRODUCT_ID_PROPERTY: &str = "ProductId";

/// The two properties a metered product's identity is built out of, which are therefore the
/// create-only properties of the type: the resource IS the binding of that endpoint and that
/// product, and neither `PutMeteredProduct` nor `DeleteMeteredProduct` changes either half of
/// one.
pub(crate) const METERED_PRODUCT_IDENTITY: &[&str] =
    &[LICENSE_ENDPOINT_ID_PROPERTY, PRODUCT_ID_PROPERTY];

/// The attribute NAMES an [`DEADLINE_METERED_PRODUCT`] publishes, sorted as a resource's own
/// attribute map holds them.
///
/// Source: the type's own "Return values" section — the ARN the binding is addressed by, beside
/// the family the product belongs to, the port its licences are served on and the vendor that
/// publishes it. The last three are rows of that service's own published catalogue, so each is
/// read off its own `ListMeteredProducts`; the ARN is composed from the pair the binding is
/// ([`metered_product_arn`]), that service minting none for a metered product.
pub(crate) const METERED_PRODUCT_ATTRIBUTE_NAMES: &[&str] =
    &[METERED_PRODUCT_ARN_ATTRIBUTE, "Family", "Port", "Vendor"];

/// The attribute that carries that ARN, which is also what this type's `Ref` returns.
pub(crate) const METERED_PRODUCT_ARN_ATTRIBUTE: &str = "Arn";

/// The segment a metered product's ARN carries after the licence endpoint it is metered against,
/// before the product's own id — the path `PutMeteredProduct` and `DeleteMeteredProduct` bind
/// the pair under, singular as every resource segment of an ARN is.
const METERED_PRODUCT_ARN_PATH: &str = "metered-product";

/// The ARN of the binding of `product_id` to `license_endpoint_id`, in `region`.
///
/// The ONE place it is built, so the stand-in the naming rules compute and the value the create
/// reports cannot be built differently.
fn metered_product_arn(region: &str, license_endpoint_id: &str, product_id: &str) -> String {
    ::emulator_server::emulator_arn(
        DEADLINE_SIGNING_NAME,
        region,
        &format!(
            "{LICENSE_ENDPOINT_ARN_PATH}/{license_endpoint_id}/{METERED_PRODUCT_ARN_PATH}/\
             {product_id}"
        ),
    )
}

/// Those of the attributes that are members of `MeteredProductSummary`, as
/// `(attribute, member)`.
const METERED_PRODUCT_ATTRIBUTES: &[(&str, &str)] = &[
    ("Family", "family"),
    ("Port", "port"),
    ("Vendor", "vendor"),
];

/// The members `ListMeteredProducts` reports one endpoint's products in, and the member of one
/// such record that carries the product's own id.
const METERED_PRODUCT_LIST_MEMBER: &str = "meteredProducts";
const METERED_PRODUCT_ID_MEMBER: &str = "productId";

/// The member a paged listing of that service carries its continuation token in, on the request
/// and on the answer alike (`ListMeteredProducts`'s `@paginated` `inputToken`/`outputToken`).
const PAGINATION_TOKEN_QUERY: &str = "nextToken";

/// How many pages of `ListMeteredProducts` one read of a product walks before it gives up.
///
/// An endpoint meters at most the rows that service's own catalogue publishes, so a handful of
/// full pages is already past every answer, and it is what keeps the walk below finite.
const MOST_METERED_PRODUCT_PAGES: usize = 8;

/// What `Ref` returns for the licence endpoint an [`DEADLINE_LICENSE_ENDPOINT`] declares, and
/// what `Fn::GetAtt` reads off it — this type's row of the return-value table
/// ([`super::template::return_values`]), carried HERE beside the arms that provision the
/// resource so the one spelling of the endpoint's ARN serves both.
///
/// "Ref returns the Arn" — the ARN that service holds the endpoint under, which is the type's
/// primary identifier and the value its own `Arn` attribute carries, so the two readers of an
/// endpoint's identity carry one string.
///
/// AWS Deadline Cloud MINTS the id that ARN is built around: `CreateLicenseEndpoint` takes no
/// identifier and answers an id of the form its own model fixes (`^le-[0-9a-f]{32}$`, so
/// [`LICENSE_ENDPOINT_ID_PREFIX`] and [`LICENSE_ENDPOINT_ID_DIGITS`] hexadecimal characters),
/// with the ARN built around it the way that service builds one
/// (`license_endpoint_arn` in its own state module). So both the ARN here and the id beside it
/// are STAND-INS of those forms, which [`super::provisioning`] re-points at what the create
/// really answered ([`create_license_endpoint`]).
///
/// The other three published attributes are not computed here: the DNS name, the status and the
/// status message are that service's own report of the endpoint, so each stands as the document
/// a not-yet-created resource publishes ([`template::service_assigned_document`]) until the
/// create reports what that service really answered.
pub(crate) fn license_endpoint_row(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    for attribute in LICENSE_ENDPOINT_ATTRIBUTE_NAMES {
        attributes.insert(
            (*attribute).to_string(),
            template::service_assigned_document(name, attribute),
        );
    }
    let license_endpoint_id = crate::state::template::generated_service_id(
        LICENSE_ENDPOINT_ID_PREFIX,
        name,
        LICENSE_ENDPOINT_ID_DIGITS,
    );
    let arn = ::emulator_server::emulator_arn(
        DEADLINE_SIGNING_NAME,
        region,
        &format!("{LICENSE_ENDPOINT_ARN_PATH}/{license_endpoint_id}"),
    );
    attributes.insert(LICENSE_ENDPOINT_ARN_ATTRIBUTE.to_string(), arn.clone());
    attributes.insert(
        LICENSE_ENDPOINT_ID_ATTRIBUTE.to_string(),
        license_endpoint_id,
    );
    (arn, attributes)
}

/// The same for the metered product an [`DEADLINE_METERED_PRODUCT`] declares.
///
/// "Ref returns the Arn" here too, and the ARN is composed out of the pair the binding is
/// ([`metered_product_arn`]) — the licence endpoint's id and the product's, which the
/// declaration itself states. The endpoint's id is the STAND-IN one until its own create has
/// answered, so the ARN here carries that stand-in and [`super::provisioning`] re-points it at
/// the id that service really minted, exactly as it re-points the endpoint's own identity.
///
/// The other three published attributes are rows of that service's own published catalogue,
/// which no naming rule can compute, so each stands in until [`create_metered_product`] reports
/// what it really answered.
pub(crate) fn metered_product_row(
    region: &str,
    name: &str,
    properties: &Value,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    for attribute in METERED_PRODUCT_ATTRIBUTE_NAMES {
        attributes.insert(
            (*attribute).to_string(),
            template::service_assigned_document(name, attribute),
        );
    }
    // A declaration that states neither half of the binding names no metered product at all, so
    // the resource keeps the name the naming rules computed and the owning service's own
    // validation of the absent member is what judges it.
    let Some((license_endpoint_id, product_id)) = declared_pair(properties) else {
        return (name.to_string(), attributes);
    };
    let arn = metered_product_arn(region, &license_endpoint_id, &product_id);
    attributes.insert(METERED_PRODUCT_ARN_ATTRIBUTE.to_string(), arn.clone());
    (arn, attributes)
}

/// The prefix and the width of the id AWS Deadline Cloud mints for a licence endpoint, which
/// `LicenseEndpointId`'s own pattern fixes (`^le-[0-9a-f]{32}$`), and the resource path such an
/// endpoint's ARN carries before that id — the form that service itself mints
/// (`license_endpoint_resource_path` in its own state module).
const LICENSE_ENDPOINT_ID_PREFIX: &str = "le";
const LICENSE_ENDPOINT_ID_DIGITS: usize = 32;
const LICENSE_ENDPOINT_ARN_PATH: &str = "license-endpoint";

/// Create the resource one of the two Deadline Cloud licensing types declares, in the service
/// that OWNS it — so a client that deployed the stack reads it back through that service's own
/// `GetLicenseEndpoint` or `ListMeteredProducts` for the identity the stack published, rather
/// than holding an id nothing created.
pub(super) async fn create_deadline_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    match resource_kind {
        Resource::LicenseEndpoint => {
            create_license_endpoint(ctx, region, resource, propagated).await
        }
        Resource::MeteredProduct => create_metered_product(ctx, region, resource).await,
    }
}

/// Create the licence endpoint an `AWS::Deadline::LicenseEndpoint` declares.
///
/// The declaration IS the request, each property under the member of the same name with a
/// lower-cased initial, with the tags CloudFormation gives the endpoint as that create's own tag
/// MAP. What comes back is the ARN that service holds the endpoint under, built around the id it
/// minted, which no naming rule could compute: it is this resource's physical id, and the values
/// the type publishes are read off that service's own report of the endpoint it has just made.
async fn create_license_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, LICENSE_ENDPOINT_PROPERTIES)?;
    let mut request = Map::new();
    for (property, member) in LICENSE_ENDPOINT_MEMBERS {
        if let Some(value) = declared(&resource.properties, property) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        DEADLINE_SIGNING_NAME,
        region,
        CREATE_LICENSE_ENDPOINT,
        "POST",
        LICENSE_ENDPOINTS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(license_endpoint_id) = reported_text(&answered, LICENSE_ENDPOINT_ID_MEMBER) else {
        // The create answered 2xx without the id its output models. Nothing addresses a licence
        // endpoint by an identity nothing minted, so this is reported as a failure rather than
        // recorded as a resource with a physical id this module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_LICENSE_ENDPOINT} answered no {LICENSE_ENDPOINT_ID_MEMBER}"),
        });
    };
    let reported = reported_license_endpoint(ctx, region, &license_endpoint_id).await?;
    let attributes = license_endpoint_attributes(reported.as_ref());
    let Some(arn) = attributes.get(LICENSE_ENDPOINT_ARN_ATTRIBUTE).cloned() else {
        // That service holds every endpoint under an ARN and reports it beside the endpoint, so
        // an answer carrying none leaves nothing the type's `Ref` could resolve to.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{GET_LICENSE_ENDPOINT} reported no ARN for {license_endpoint_id}"),
        });
    };
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Meter the product an `AWS::Deadline::MeteredProduct` declares against the licence endpoint it
/// names, through that service's own `PutMeteredProduct`.
///
/// Both halves of the binding are URI labels of that call, which carries no body at all, so the
/// declaration travels entirely in the path. Everything about it is that service's to decide: a
/// product id its published catalogue holds no row for and an endpoint this account does not
/// hold are its own refusals, which fail the resource and roll the stack back rather than
/// publishing a binding nothing holds.
async fn create_metered_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, METERED_PRODUCT_PROPERTIES)?;
    let (license_endpoint_id, product_id) = declared_binding(resource)?;
    call_rest_json_named(
        ctx,
        DEADLINE_SIGNING_NAME,
        region,
        PUT_METERED_PRODUCT,
        "PUT",
        &metered_product_uri(&license_endpoint_id, &product_id),
        None,
    )
    .await?;
    // What the type publishes is the catalogue row that service holds for the product, read off
    // its own listing of the endpoint's products rather than computed here — beside the ARN the
    // binding is addressed by, which is composed out of the pair it is.
    let reported = reported_metered_product(ctx, region, &license_endpoint_id, &product_id).await?;
    let mut attributes = reported
        .as_ref()
        .map(|record| reported_attributes(record, METERED_PRODUCT_ATTRIBUTES))
        .unwrap_or_default();
    let arn = metered_product_arn(region, &license_endpoint_id, &product_id);
    attributes.insert(METERED_PRODUCT_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Whether AWS Deadline Cloud has finished standing up the licence endpoint a stack created.
///
/// `CreateLicenseEndpoint` answers the endpoint [`LICENSE_ENDPOINT_CREATE_IN_PROGRESS`], in
/// which it serves no licence, and that service reports it [`LICENSE_ENDPOINT_READY`] once it
/// does — so the resource's creation is finished once it reports it there. An endpoint it no
/// longer holds, or one it reports in any other status, is not coming up: nothing is left to
/// finish it, so the resource fails on the status message that service reported.
pub(super) async fn license_endpoint_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = reported_license_endpoint(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(unstabilised_reason(
            DEADLINE_LICENSE_ENDPOINT,
            physical_resource_id,
            None,
        )));
    };
    let status = reported_text(&reported, "status").unwrap_or_default();
    match status.as_str() {
        LICENSE_ENDPOINT_READY => Ok(Readiness::Ready),
        LICENSE_ENDPOINT_CREATE_IN_PROGRESS => Ok(Readiness::Pending(status)),
        _ => Ok(Readiness::Failed(unstabilised_reason(
            DEADLINE_LICENSE_ENDPOINT,
            physical_resource_id,
            reported_text(&reported, "statusMessage").as_deref(),
        ))),
    }
}

/// The attributes the endpoint publishes now that that service reports it serving licences: its
/// `Status`, which was [`LICENSE_ENDPOINT_CREATE_IN_PROGRESS`] when the create answered, and the
/// DNS name and status message beside it, read off the endpoint again.
pub(super) async fn license_endpoint_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let reported = reported_license_endpoint(ctx, region, physical_resource_id).await?;
    Ok(license_endpoint_attributes(reported.as_ref()))
}

/// Delete the resource one of the two types declares, from the service that owns it.
pub(super) async fn delete_deadline_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (operation, uri) = match resource_kind {
        Resource::LicenseEndpoint => (
            DELETE_LICENSE_ENDPOINT,
            license_endpoint_uri(&resource.physical_resource_id),
        ),
        Resource::MeteredProduct => {
            let (license_endpoint_id, product_id) = declared_binding(resource)?;
            (
                DELETE_METERED_PRODUCT,
                metered_product_uri(&license_endpoint_id, &product_id),
            )
        }
    };
    match call_rest_json_named(
        ctx,
        DEADLINE_SIGNING_NAME,
        region,
        operation,
        "DELETE",
        &uri,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        // A resource that service no longer holds is already in the state the delete asks for,
        // judged on the CODE its 404 carries.
        Err(refusal) if refusal.code == DEADLINE_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether AWS Deadline Cloud has finished removing the licence endpoint a stack deleted.
///
/// `DeleteLicenseEndpoint` does not take the endpoint away while the caller waits:
/// `LicenseEndpointStatus` carries a status of its own for one on the way out
/// ([`LICENSE_ENDPOINT_DELETE_IN_PROGRESS`]) and that service goes on reporting the endpoint in
/// it until the take-down is through. So the removal is finished only once it no longer holds
/// the endpoint at all — which is what keeps a teardown from deleting the VPC and the subnets
/// the endpoint is still placed in.
pub(super) async fn license_endpoint_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some(reported) = reported_license_endpoint(ctx, region, physical_resource_id).await? else {
        return Ok(Removal::Gone);
    };
    Ok(Removal::Pending(
        reported_text(&reported, "status").unwrap_or_else(|| {
            LICENSE_ENDPOINT_DELETE_IN_PROGRESS.to_string()
        }),
    ))
}

/// The resource's configuration as AWS Deadline Cloud reports it, for drift detection.
///
/// A licence endpoint is reported under the property names the type declares its members as; a
/// metered product carries no configuration beyond the pair that identifies it, so a binding
/// that service still holds is reported as holding no property evidence — a property the actual
/// document does not carry is not evidence of anything ([`super::drift`]) — and one it no longer
/// holds was deleted, which `None` reports.
pub(super) async fn describe_deadline_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    match resource_kind {
        Resource::LicenseEndpoint => {
            let Some(reported) =
                reported_license_endpoint(ctx, region, &resource.physical_resource_id).await?
            else {
                return Ok(None);
            };
            Ok(Some(reported_as_properties(
                &reported,
                LICENSE_ENDPOINT_REPORTED_PROPERTIES,
            )))
        }
        Resource::MeteredProduct => {
            let (license_endpoint_id, product_id) = declared_binding(resource)?;
            let reported =
                reported_metered_product(ctx, region, &license_endpoint_id, &product_id).await?;
            Ok(reported.map(|_| Value::Object(Map::new())))
        }
    }
}

/// The attributes of a licence endpoint, read off that service's own report of it the one way
/// every reader here reads one. An endpoint it no longer holds contributes none, so the resource
/// keeps whatever the naming rules computed rather than taking an empty value.
fn license_endpoint_attributes(reported: Option<&Value>) -> BTreeMap<String, String> {
    reported
        .map(|record| reported_attributes(record, LICENSE_ENDPOINT_ATTRIBUTES))
        .unwrap_or_default()
}

/// AWS Deadline Cloud's own report of the ONE licence endpoint `license_endpoint_id` names, or
/// `None` for an endpoint it does not hold ([`DEADLINE_RESOURCE_NOT_FOUND`], judged on the CODE).
///
/// The one place that call is made and that code is matched, so the readiness wait, the removal
/// wait, the attributes and the drift read cannot come to judge a missing endpoint differently.
async fn reported_license_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    license_endpoint_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        DEADLINE_SIGNING_NAME,
        region,
        GET_LICENSE_ENDPOINT,
        "GET",
        &license_endpoint_uri(license_endpoint_id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == DEADLINE_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// That service's own record of ONE metered product of one endpoint, out of the listing it
/// answers an endpoint's products in, or `None` where the endpoint meters no such product (and
/// for an endpoint it no longer holds at all, which meters nothing).
///
/// The listing is walked page by page on the token it answers, so a product is not read as
/// absent merely because it sits past the first page.
async fn reported_metered_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    license_endpoint_id: &str,
    product_id: &str,
) -> Result<Option<Value>, Refusal> {
    let collection = metered_products_uri(license_endpoint_id);
    let mut next: Option<String> = None;
    for _ in 0..MOST_METERED_PRODUCT_PAGES {
        let uri = match next.take() {
            Some(token) => format!(
                "{collection}?{PAGINATION_TOKEN_QUERY}={}",
                percent_encoded(&token)
            ),
            None => collection.clone(),
        };
        let answered = match call_rest_json_named(
            ctx,
            DEADLINE_SIGNING_NAME,
            region,
            LIST_METERED_PRODUCTS,
            "GET",
            &uri,
            None,
        )
        .await
        {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == DEADLINE_RESOURCE_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
        if let Some(listed) = answered.get(METERED_PRODUCT_LIST_MEMBER).and_then(Value::as_array) {
            if let Some(found) = listed.iter().find(|record| {
                reported_text(record, METERED_PRODUCT_ID_MEMBER).as_deref() == Some(product_id)
            }) {
                return Ok(Some(found.clone()));
            }
        }
        match reported_text(&answered, PAGINATION_TOKEN_QUERY) {
            Some(token) => next = Some(token),
            None => return Ok(None),
        }
    }
    Ok(None)
}

/// The two halves of the binding an `AWS::Deadline::MeteredProduct` declares, as its own
/// properties state them — the licence endpoint's id having been re-pointed at what its create
/// answered by the time this arm runs ([`super::super::provisioning::repoint_references`]).
///
/// A declaration stating neither is one no call could be addressed by, which is reported as a
/// failure rather than sent as a path with an empty label.
fn declared_binding(resource: &StoredResource) -> Result<(String, String), Refusal> {
    declared_pair(&resource.properties).ok_or_else(|| Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "{DEADLINE_METERED_PRODUCT} needs both {LICENSE_ENDPOINT_ID_PROPERTY} and \
             {PRODUCT_ID_PROPERTY}"
        ),
    })
}

/// The pair a declaration of that type states, or `None` where it states either half as nothing.
///
/// The ONE reading of the declaration, so the ARN the naming rules compute for the binding and
/// the calls the arms address it by cannot read it differently.
fn declared_pair(properties: &Value) -> Option<(String, String)> {
    let license_endpoint_id = declared(properties, LICENSE_ENDPOINT_ID_PROPERTY)
        .map(attribute_text)
        .filter(|stated| !stated.is_empty())?;
    let product_id = declared(properties, PRODUCT_ID_PROPERTY)
        .map(attribute_text)
        .filter(|stated| !stated.is_empty())?;
    Some((license_endpoint_id, product_id))
}

/// The declared property `property`, or `None` where the declaration states it as nothing: a
/// property stated as JSON `null` is one the declaration does not state, so nothing is sent for
/// it and the owning service's own default is what a member nobody set carries.
fn declared<'a>(properties: &'a Value, property: &str) -> Option<&'a Value> {
    properties.get(property).filter(|value| !value.is_null())
}

/// The URI ONE licence endpoint is addressed at, and the collection of its metered products
/// beneath it.
///
/// `identifier` is either the ARN the type publishes for the endpoint — this resource's physical
/// id — or the endpoint's own id, which another type's declaration names it by; the label every
/// call of that service binds is [`license_endpoint_id_of`] either way.
fn license_endpoint_uri(identifier: &str) -> String {
    format!(
        "{LICENSE_ENDPOINTS_URI}/{}",
        percent_encoded(license_endpoint_id_of(identifier))
    )
}

/// The licence endpoint id inside `identifier`: the last `/`-separated segment, which for an ARN
/// of an endpoint is the id its resource field carries after
/// [`LICENSE_ENDPOINT_ARN_PATH`], and for the id itself is the whole of it.
fn license_endpoint_id_of(identifier: &str) -> &str {
    identifier.rsplit('/').next().unwrap_or(identifier)
}

fn metered_products_uri(license_endpoint_id: &str) -> String {
    format!(
        "{}/{METERED_PRODUCTS_SEGMENT}",
        license_endpoint_uri(license_endpoint_id)
    )
}

fn metered_product_uri(license_endpoint_id: &str, product_id: &str) -> String {
    format!(
        "{}/{}",
        metered_products_uri(license_endpoint_id),
        percent_encoded(product_id)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both types are ones a template may DECLARE and ones something PROVISIONS: a published
    /// type the catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", and a recognised type with no provisioner would deploy as
    /// declared-only, reporting a stack resource nothing created.
    #[test]
    fn both_types_are_recognized_and_provisioned() {
        for resource_type in [DEADLINE_LICENSE_ENDPOINT, DEADLINE_METERED_PRODUCT] {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
                 it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
            assert!(
                resource_of(resource_type).is_some(),
                "case {resource_type:?}: expected this family to claim it, it does not"
            );
        }
    }

    /// Each resource is addressed by the ARN the type publishes for it, which no naming rule
    /// could compute: the licence endpoint's carries the id AWS Deadline Cloud minted, and the
    /// metered product's carries that endpoint's id beside the product it binds.
    #[test]
    fn the_identities_are_the_ones_each_resource_is_addressed_by() {
        for resource_type in [DEADLINE_LICENSE_ENDPOINT, DEADLINE_METERED_PRODUCT] {
            assert!(
                crate::state::template::identity_is_service_assigned(resource_type),
                "case {resource_type:?}: expected the identity to be the one that service's own \
                 answer decides, it is not"
            );
        }
        assert_eq!(
            crate::state::template::replacement_properties(DEADLINE_METERED_PRODUCT),
            METERED_PRODUCT_IDENTITY,
            "case {DEADLINE_METERED_PRODUCT:?}: expected both halves of the binding to be \
             create-only, got {:?}",
            crate::state::template::replacement_properties(DEADLINE_METERED_PRODUCT)
        );
    }

    /// Every property an arm maps onto a call, and every property it reports back, is one the
    /// type publishes — so the request a declaration builds and the configuration drift compares
    /// cannot drift from the published list.
    #[test]
    fn mapped_members_are_published_properties() {
        let rows: &[(&str, Vec<&str>, &[&str])] = &[
            (
                DEADLINE_LICENSE_ENDPOINT,
                LICENSE_ENDPOINT_MEMBERS
                    .iter()
                    .map(|(property, _)| *property)
                    .chain(
                        LICENSE_ENDPOINT_REPORTED_PROPERTIES
                            .iter()
                            .map(|(property, _)| *property),
                    )
                    .collect(),
                LICENSE_ENDPOINT_PROPERTIES,
            ),
            (
                DEADLINE_METERED_PRODUCT,
                METERED_PRODUCT_IDENTITY.to_vec(),
                METERED_PRODUCT_PROPERTIES,
            ),
        ];
        for (resource_type, mapped, published) in rows {
            for property in mapped {
                assert!(
                    published.contains(property),
                    "case {resource_type:?} / {property:?}: expected it to be a property the \
                     type publishes, the published list is {published:?}"
                );
            }
        }
    }

    /// One row of the attribute check below: the type, the attribute names it publishes, and
    /// the `(attribute, member)` pairs its arm reads off that service's own answer.
    type AttributeRow = (
        &'static str,
        &'static [&'static str],
        &'static [(&'static str, &'static str)],
    );

    /// Every attribute name either type publishes is one its arm reads off the owning service's
    /// own answer, or the ARN these arms compose for the resource — so the stand-in table and the
    /// reported values cannot name different attributes.
    #[test]
    fn published_attributes_are_read_off_the_owning_service() {
        let rows: &[AttributeRow] = &[
            (
                DEADLINE_LICENSE_ENDPOINT,
                LICENSE_ENDPOINT_ATTRIBUTE_NAMES,
                LICENSE_ENDPOINT_ATTRIBUTES,
            ),
            (
                DEADLINE_METERED_PRODUCT,
                METERED_PRODUCT_ATTRIBUTE_NAMES,
                METERED_PRODUCT_ATTRIBUTES,
            ),
        ];
        for (resource_type, names, read) in rows {
            for name in *names {
                // The metered product's ARN is the one published value that service mints none
                // of, so it is composed out of the pair the binding is rather than read.
                if *resource_type == DEADLINE_METERED_PRODUCT
                    && *name == METERED_PRODUCT_ARN_ATTRIBUTE
                {
                    continue;
                }
                assert!(
                    read.iter().any(|(attribute, _)| attribute == name),
                    "case {resource_type:?} / {name:?}: expected the arm to read it off that \
                     service's answer, it reads {read:?}"
                );
            }
        }
    }

    /// The URIs these arms address are the `@http` bindings of the operations they name, and the
    /// endpoint label they bind is read out of the identity the type publishes.
    #[test]
    fn the_uris_are_the_modelled_bindings() {
        let license_endpoint_id = "le-0123456789abcdef0123456789abcdef";
        let published = format!(
            "arn:aws:{DEADLINE_SIGNING_NAME}:us-west-2:000000000000:\
             {LICENSE_ENDPOINT_ARN_PATH}/{license_endpoint_id}"
        );
        let product_id = "nuke-15";
        for identifier in [license_endpoint_id, published.as_str()] {
            assert_eq!(
                license_endpoint_uri(identifier),
                format!("{LICENSE_ENDPOINTS_URI}/{license_endpoint_id}"),
                "case {identifier:?}: expected the modelled binding, got {:?}",
                license_endpoint_uri(identifier)
            );
            assert_eq!(
                metered_product_uri(identifier, product_id),
                format!(
                    "{LICENSE_ENDPOINTS_URI}/{license_endpoint_id}/{METERED_PRODUCTS_SEGMENT}/\
                     {product_id}"
                ),
                "case {identifier:?}: expected the modelled binding, got {:?}",
                metered_product_uri(identifier, product_id)
            );
        }
    }

    /// A metered product whose declaration names both halves of the binding is addressed by
    /// them — the ARN the type publishes being composed out of them, and every call of that
    /// service binding them as its labels — while one that names neither is reported as a failure
    /// rather than sent as a path with an empty label, and keeps the name the naming rules gave
    /// it.
    #[test]
    fn the_binding_comes_from_the_declaration() {
        let region = "eu-west-1";
        let license_endpoint_id = "le-0123456789abcdef0123456789abcdef";
        let product_id = "maya-2025";
        let bound = declared_resource(::serde_json::json!({
            LICENSE_ENDPOINT_ID_PROPERTY: license_endpoint_id,
            PRODUCT_ID_PROPERTY: product_id,
        }));
        assert_eq!(
            declared_binding(&bound).ok(),
            Some((license_endpoint_id.to_string(), product_id.to_string())),
            "case \"both halves\": expected the declared pair, got {:?}",
            declared_binding(&bound).ok()
        );
        let (published, attributes) =
            metered_product_row(region, "Stack-Product-ABC", &bound.properties, BTreeMap::new());
        let expected = format!(
            "arn:aws:{DEADLINE_SIGNING_NAME}:{region}:{}:{LICENSE_ENDPOINT_ARN_PATH}/\
             {license_endpoint_id}/{METERED_PRODUCT_ARN_PATH}/{product_id}",
            ::emulator_server::emulator_account_id()
        );
        assert_eq!(
            published, expected,
            "case \"both halves\": expected the ARN the pair composes, got {published:?}"
        );
        assert_eq!(
            attributes.get(METERED_PRODUCT_ARN_ATTRIBUTE).cloned(),
            Some(expected),
            "case \"both halves\": expected the published attribute to carry that same ARN, got \
             {attributes:?}"
        );
        for case in [
            ::serde_json::json!({ PRODUCT_ID_PROPERTY: "maya-2025" }),
            ::serde_json::json!({ LICENSE_ENDPOINT_ID_PROPERTY: "le-0" }),
            ::serde_json::json!({}),
        ] {
            let resource = declared_resource(case.clone());
            assert!(
                declared_binding(&resource).is_err(),
                "case {case:?}: expected a failure for a half-stated binding, got {:?}",
                declared_binding(&resource).ok()
            );
            let (published, _) =
                metered_product_row(region, "Stack-Product-ABC", &resource.properties, BTreeMap::new());
            assert_eq!(
                published, "Stack-Product-ABC",
                "case {case:?}: expected the computed name for a declaration that names no \
                 binding, got {published:?}"
            );
        }
    }

    /// One declared resource, as the deployment records it before its create is made.
    fn declared_resource(properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Product".to_string(),
            resource_type: DEADLINE_METERED_PRODUCT.to_string(),
            physical_resource_id: String::new(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }
}
