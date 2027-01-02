// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of API PORTAL's own control plane: the product an
//! `AWS::APIPortal::Product` declares, the product page an `AWS::APIPortal::ProductPage`
//! declares under it, the portal an `AWS::APIPortal::Portal` declares and the sharing policy an
//! `AWS::APIPortal::ProductSharingPolicy` puts on a product. One file of [`super`]'s per-type
//! arms and of its catalogue, dispatched to by its `Provisioner::ApiPortalResource` variant,
//! which carries which of the four the declaration is ([`Resource`]).
//!
//! Each resource is created by that service's own create call — `CreateProduct`,
//! `CreateProductPage`, `CreatePortal`, `PutProductSharingPolicy` — read back by its own
//! `GetProduct`, `GetProductPage`, `GetPortal` or `GetProductSharingPolicy`, changed by its own
//! `UpdateProduct`, `UpdateProductPage`, `UpdatePortal` or a repeated put, and removed by its
//! matching `Delete…`, over the `restJson1` wire that service publishes
//! (`smithy_query(query="service_info",model_path="services/\
//! service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/\
//! com-amazonaws-apiportal-apiportalcontrolservice.json")`: `restJson1`, `sdkId: APIPortal`,
//! `sigv4Name: apiportal`). So a resource a stack creates is the same resource a client's own
//! call would have created, and that service's own read reports it — which is also what makes
//! that service's own validation the judge of a declaration it will not accept: a page naming a
//! product it holds none of, a portal including a product ARN it resolves to nothing, a sharing
//! policy whose document is not a policy. Each of those fails the RESOURCE and rolls the stack
//! back, rather than reporting a resource nothing holds.
//!
//! ## What identifies each of them
//!
//! None of these identities is a value a naming rule could compute: `CreateProduct`,
//! `CreateProductPage` and `CreatePortal` take no identifier at all and each answers the id that
//! service MINTED together with the ARN it built around it. The ARN is the handle the model
//! names each type by — `ProductArn`, `ProductPageArn` and `PortalArn` each carry an
//! `@arnReference` to the type they belong to
//! (`smithy_query(query="shape",shape="ProductArn,ProductPageArn,PortalArn")`) — so it is the
//! type's primary identifier: this resource's physical id, the value its `Ref` returns, and the
//! ARN attribute it publishes, with the minted id beside it as the type's other published return
//! value.
//!
//! A SHARING POLICY mints nothing: `PutProductSharingPolicy` "creates or replaces the sharing
//! policy of a product" and the policy is addressed by that product alone, so the product's own
//! id is this resource's identity and the one value the type publishes.
//!
//! ## What a declaration states
//!
//! A declared property IS the member of the same name on the owning call with its initial letter
//! lower-cased, at every depth the declaration nests it ([`lower_camel_members`]), so the
//! evaluated property document is the request; a declared property no arm maps onto it is
//! REFUSED rather than dropped ([`refuse_unmapped_properties`]), so a stack never reports a
//! resource configured with less than its declaration asked for. The TAG map every create of
//! this service takes carries the tags CloudFormation gives the resource beside the ones its
//! declaration asks for, and a CHANGED set reaches a resource the stack already has through that
//! service's own `TagResource` and `UntagResource` ([`retag_apiportal_resource`]).
//!
//! Two properties are not members of the call they belong to. A product's DISPLAY ORDER is one:
//! `CreateProduct` has no `displayOrder` member — the order is over pages that do not exist
//! until the product does — while `UpdateProduct` does, so a declaration stating one is applied
//! by that patch right after the create. A policy's DOCUMENT is the other kind: `policyDocument`
//! is TEXT, so a template that writes the policy as an object has that object sent as its JSON
//! text ([`attribute_text`]) rather than walked member by member, the keys inside a policy being
//! the document's own and not modelled member names.
//!
//! ## Which product a child names
//!
//! A product page and a sharing policy are each addressed under the product their declaration
//! names, and that product is stated either as the id every URI of that service takes or as the
//! ARN the product's own `Ref` returns — so both are read to the one product id
//! ([`named_product_id`]), and a portal's included products are read the same way in the
//! opposite direction ([`included_product_arns`]), each entry reaching `CreatePortal` as the ARN
//! that call takes. A declaration naming no product at all is refused rather than sent as a URI
//! that addresses something else.

use super::*;

/// Which of the four API Portal resources a declaration is, carried by the one `Provisioner`
/// variant these arms are reached through so the four share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::APIPortal::Product`.
    Product,
    /// `AWS::APIPortal::ProductPage`.
    ProductPage,
    /// `AWS::APIPortal::Portal`.
    Portal,
    /// `AWS::APIPortal::ProductSharingPolicy`.
    ProductSharingPolicy,
}

/// The PRODUCT: "a product groups Managed APIs with their API pages and product pages so a
/// portal can publish them together".
pub(in crate::state) const APIPORTAL_PRODUCT: &str = "AWS::APIPortal::Product";

/// The PRODUCT PAGE: a page of free-form documentation inside one product.
pub(in crate::state) const APIPORTAL_PRODUCT_PAGE: &str = "AWS::APIPortal::ProductPage";

/// The PORTAL: "a portal that publishes documentation for the products it includes".
pub(in crate::state) const APIPORTAL_PORTAL: &str = "AWS::APIPortal::Portal";

/// The SHARING POLICY of a product: "the policy controls which other accounts can read the
/// product".
pub(in crate::state) const APIPORTAL_PRODUCT_SHARING_POLICY: &str =
    "AWS::APIPortal::ProductSharingPolicy";

/// Which of the four a resource type is, or `None` for a type that is not one of this family's —
/// the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue, the naming rules and the provisioning arms cannot disagree about which type is
/// which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        APIPORTAL_PRODUCT => Some(Resource::Product),
        APIPORTAL_PRODUCT_PAGE => Some(Resource::ProductPage),
        APIPORTAL_PORTAL => Some(Resource::Portal),
        APIPORTAL_PRODUCT_SHARING_POLICY => Some(Resource::ProductSharingPolicy),
        _ => None,
    }
}

/// Every `AWS::APIPortal::*` type a template may declare, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) and the catalogue of the types this
/// emulator publishes return values for
/// ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are each checked against it, so a
/// type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_APIPORTAL_TYPE: &[&str] = &[
    APIPORTAL_PRODUCT,
    APIPORTAL_PRODUCT_PAGE,
    APIPORTAL_PORTAL,
    APIPORTAL_PRODUCT_SHARING_POLICY,
];

/// That service's signing name, which is also its ARN namespace (that model's `sigv4Name` and
/// `awsService.arnNamespace`) — the wire these calls are written on, as that service's own
/// suites drive it.
pub(in crate::state) const APIPORTAL_SIGNING_NAME: &str = "apiportal";

/// The error code that service answers a call whose id or ARN names no resource it holds
/// (`ResourceNotFoundException`, 404, modelled on every read, update and delete of this family).
///
/// Judged on the CODE and never on a message, which carries the request's own identifier.
const APIPORTAL_NOT_FOUND: &str = "ResourceNotFoundException";

/// The collections this service binds its operations to: every product of the account, every
/// portal of the account, and the tag plane one resource's tags are addressed in by ARN.
const PRODUCTS_URI: &str = "/products";
const PORTALS_URI: &str = "/portals";
const TAGS_URI: &str = "/tags";

/// The sub-collections one product holds, as the operation URIs spell them.
const PRODUCT_PAGES_SEGMENT: &str = "productpages";
const SHARING_POLICY_SEGMENT: &str = "sharingpolicy";

/// The member every create of this service carries a tag MAP in, and the query parameter
/// `UntagResource` takes the keys to drop in, repeated per key.
const TAGS_MEMBER: &str = "tags";
const TAG_KEYS_PARAMETER: &str = "tagKeys";

/// The members each create and each read of this family answer the resource's identity and its
/// minted id in, which are the values each type publishes.
const PRODUCT_ID_MEMBER: &str = "productId";
const PRODUCT_ARN_MEMBER: &str = "productArn";
const PRODUCT_PAGE_ID_MEMBER: &str = "productPageId";
const PRODUCT_PAGE_ARN_MEMBER: &str = "productPageArn";
const PORTAL_ID_MEMBER: &str = "portalId";
const PORTAL_ARN_MEMBER: &str = "portalArn";

/// The attribute names each type publishes through `Fn::GetAtt`, in the SORTED order a resource's
/// own attribute map holds them — so the names [`published_attributes`] reports are the keys a
/// resource really answers ([`crate::state::template::published_attribute_names`] is held to
/// exactly that).
///
/// Each of the three MINTED resources publishes the ARN that service built for it — which is also
/// this resource's physical id and what its `Ref` returns — and the id inside it. A sharing
/// policy publishes the product it is on, which is its whole identity.
pub(in crate::state) const PRODUCT_ARN_ATTRIBUTE: &str = "ProductArn";
pub(in crate::state) const PRODUCT_ID_ATTRIBUTE: &str = "ProductId";
pub(in crate::state) const PRODUCT_STATUS_ATTRIBUTE: &str = "Status";
pub(in crate::state) const PRODUCT_PAGE_ARN_ATTRIBUTE: &str = "ProductPageArn";
pub(in crate::state) const PRODUCT_PAGE_ID_ATTRIBUTE: &str = "ProductPageId";
pub(in crate::state) const PORTAL_ARN_ATTRIBUTE: &str = "PortalArn";
pub(in crate::state) const PORTAL_ID_ATTRIBUTE: &str = "PortalId";
pub(in crate::state) const PORTAL_PUBLISH_STATUS_ATTRIBUTE: &str = "PublishStatus";
pub(in crate::state) const PORTAL_DEFAULT_DOMAIN_NAME_ATTRIBUTE: &str =
    "EndpointConfiguration.PortalDefaultDomainName";
pub(in crate::state) const PORTAL_DOMAIN_HOSTED_ZONE_ID_ATTRIBUTE: &str =
    "EndpointConfiguration.PortalDomainHostedZoneId";

const PRODUCT_ATTRIBUTES: &[&str] = &[
    PRODUCT_ARN_ATTRIBUTE,
    PRODUCT_ID_ATTRIBUTE,
    PRODUCT_STATUS_ATTRIBUTE,
];
const PRODUCT_PAGE_ATTRIBUTES: &[&str] =
    &[PRODUCT_PAGE_ARN_ATTRIBUTE, PRODUCT_PAGE_ID_ATTRIBUTE];
const PORTAL_ATTRIBUTES: &[&str] = &[
    PORTAL_DEFAULT_DOMAIN_NAME_ATTRIBUTE,
    PORTAL_DOMAIN_HOSTED_ZONE_ID_ATTRIBUTE,
    PORTAL_ARN_ATTRIBUTE,
    PORTAL_ID_ATTRIBUTE,
    PORTAL_PUBLISH_STATUS_ATTRIBUTE,
];
const SHARING_POLICY_ATTRIBUTES: &[&str] = &[PRODUCT_ID_ATTRIBUTE];

/// The values of those attributes that only the owning service decides, as the `(attribute,
/// member path)` pairs its own answer reports them under: the STATUS it judges a product's
/// membership by, the PUBLISH STATE a portal is in, and the two domains it serves that portal on.
///
/// Each is read off the create's or the patch's own answer ([`reported_values`]) rather than
/// computed, because no naming rule could know any of them — which is why each carries the EMPTY
/// stand-in until that answer is in hand, exactly as the naming rules publish it.
const PRODUCT_REPORTED_VALUES: &[(&str, &[&str])] = &[(PRODUCT_STATUS_ATTRIBUTE, &["status"])];
const PORTAL_REPORTED_VALUES: &[(&str, &[&str])] = &[
    (
        PORTAL_DEFAULT_DOMAIN_NAME_ATTRIBUTE,
        &["endpointConfiguration", "portalDefaultDomainName"],
    ),
    (
        PORTAL_DOMAIN_HOSTED_ZONE_ID_ATTRIBUTE,
        &["endpointConfiguration", "portalDomainHostedZoneId"],
    ),
    (PORTAL_PUBLISH_STATUS_ATTRIBUTE, &["publishStatus"]),
];

/// Which of those values a resource of `resource` publishes, or none for the two that publish
/// only what identifies them.
fn reported_members(resource: Resource) -> &'static [(&'static str, &'static [&'static str])] {
    match resource {
        Resource::Product => PRODUCT_REPORTED_VALUES,
        Resource::Portal => PORTAL_REPORTED_VALUES,
        Resource::ProductPage | Resource::ProductSharingPolicy => &[],
    }
}

/// The values an answer reports for the attributes only that service decides, keyed by the
/// attribute each is published under. A member the answer does not carry contributes nothing, so
/// the resource keeps the stand-in the naming rules computed rather than taking an empty value.
fn reported_values(resource: Resource, answered: &Value) -> Vec<(String, String)> {
    reported_members(resource)
        .iter()
        .filter_map(|(attribute, path)| {
            let mut value = answered;
            for member in *path {
                value = value.get(*member)?;
            }
            let reported = scalar_text(value)?;
            (!reported.is_empty()).then(|| ((*attribute).to_string(), reported))
        })
        .collect()
}

/// The attribute names a resource of `resource` publishes.
pub(in crate::state) fn published_attributes(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Product => PRODUCT_ATTRIBUTES,
        Resource::ProductPage => PRODUCT_PAGE_ATTRIBUTES,
        Resource::Portal => PORTAL_ATTRIBUTES,
        Resource::ProductSharingPolicy => SHARING_POLICY_ATTRIBUTES,
    }
}

/// [`published_attributes`] keyed by the resource TYPE, for the catalogue of what each published
/// type's schema declares ([`crate::state::template::published_attribute_names`]): `None` for a
/// type that is not one of this family's, which is the answer that catalogue falls through on.
pub(in crate::state) fn apiportal_attribute_names(
    resource_type: &str,
) -> Option<&'static [&'static str]> {
    resource_of(resource_type).map(published_attributes)
}

/// How many characters the identifier this service mints carries: `ProductId`, `ProductPageId`
/// and `PortalId` are each `@length(min: 10, max: 30)` over `^[a-z0-9]+$`
/// (`smithy_query(query="shape",shape="ProductId,ProductPageId,PortalId")`), and ten lowercase
/// hexadecimal characters is the shortest value inside that form — which is what the naming rules
/// draw for the STAND-IN identity a declaration carries until the create has answered.
pub(in crate::state) const APIPORTAL_ID_DIGITS: usize = 10;

/// The ARN a PRODUCT is named by, built exactly as that service builds one: `ProductArn`'s own
/// pattern is `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape",shape="ProductArn")`), so the resource portion is the collection
/// its URIs address, then the id.
///
/// Here, beside the arms that provision the resource, so the identity the naming rules publish
/// before the create has answered and the one those calls use cannot be built differently.
pub(in crate::state) fn apiportal_product_arn(region: &str, product_id: &str) -> String {
    ::emulator_server::emulator_arn(
        APIPORTAL_SIGNING_NAME,
        region,
        &format!("products/{product_id}"),
    )
}

/// The ARN one PAGE of a product is named by: `ProductPageArn`'s pattern nests the page's
/// collection inside the product's resource portion
/// (`…:products/[a-z0-9]{10,30}/productpages/[a-z0-9]{10,30}`).
pub(in crate::state) fn apiportal_product_page_arn(
    region: &str,
    product_id: &str,
    product_page_id: &str,
) -> String {
    ::emulator_server::emulator_arn(
        APIPORTAL_SIGNING_NAME,
        region,
        &format!("products/{product_id}/{PRODUCT_PAGES_SEGMENT}/{product_page_id}"),
    )
}

/// The ARN a PORTAL is named by, in the form the other resources of this service are named by:
/// the collection its URIs address, then the id.
pub(in crate::state) fn apiportal_portal_arn(region: &str, portal_id: &str) -> String {
    ::emulator_server::emulator_arn(
        APIPORTAL_SIGNING_NAME,
        region,
        &format!("portals/{portal_id}"),
    )
}

/// The product id one value NAMES: the text after the `products/` segment of an ARN of this
/// service, or the value itself where it is already the id every URI of that service takes.
///
/// The ONE reading of which product a value names, so the page's create, its patch, its delete
/// and the sharing policy's calls cannot address different products. A product's own `Ref`
/// returns its ARN — the type's primary identifier — while every call on a product takes the id
/// inside it, so a declaration that names the product either way reaches the same product.
pub(in crate::state) fn named_product_id(stated: &str) -> &str {
    match stated.split_once(":products/") {
        Some((_, resource)) => resource.split('/').next().unwrap_or_default(),
        None => stated,
    }
}

/// The page this resource is addressed by, as the `(product id, page id)` pair every call on a
/// page takes: the two ids inside the ARN the record carries as its physical id.
fn named_product_page(arn: &str) -> Option<(&str, &str)> {
    let (_, resource) = arn.split_once(":products/")?;
    let (product_id, rest) = resource.split_once('/')?;
    let page_id = rest.strip_prefix(PRODUCT_PAGES_SEGMENT)?.strip_prefix('/')?;
    (!product_id.is_empty() && !page_id.is_empty() && !page_id.contains('/'))
        .then_some((product_id, page_id))
}

/// The portal id an ARN of this service names: the text after its `portals/` segment, or the
/// value itself where it is already the id every URI of that service takes.
fn named_portal_id(stated: &str) -> &str {
    match stated.split_once(":portals/") {
        Some((_, resource)) => resource.split('/').next().unwrap_or_default(),
        None => stated,
    }
}

/// The declared properties this layer applies, per type: a property no arm maps onto the owning
/// call's request is refused rather than dropped silently ([`refuse_unmapped_properties`]).
///
/// Source: each type's own members read off the call it is passed to
/// (`smithy_query(query="operation",operation="CreateProduct,CreateProductPage,CreatePortal,\
/// PutProductSharingPolicy,UpdateProduct")`) — every property is the member of the same name
/// with an upper-case initial, which is what makes the evaluated property document the request —
/// beside the TAG map each of those calls takes, which carries the tags CloudFormation gives
/// every resource it provisions and so is admitted on every one of them.
fn published_properties(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Product => &[
            "ApiSelectionConfiguration",
            "Description",
            "DisplayName",
            DISPLAY_ORDER_PROPERTY,
            TAGS_PROPERTY,
        ],
        Resource::ProductPage => &["DisplayContent", PRODUCT_ID_ATTRIBUTE, TAGS_PROPERTY],
        Resource::Portal => &[
            "Authorization",
            "EndpointConfiguration",
            INCLUDED_PRODUCT_ARNS_PROPERTY,
            "LogoUri",
            "PortalContent",
            "RumAppMonitorName",
            TAGS_PROPERTY,
        ],
        Resource::ProductSharingPolicy => {
            &[POLICY_DOCUMENT_PROPERTY, PRODUCT_ID_ATTRIBUTE, TAGS_PROPERTY]
        }
    }
}

/// The declared properties that are members of the resource's own CREATE, each under that member
/// name ([`lower_initial`]).
///
/// What this leaves out is a property that is no member of that create: the tag map, which
/// travels beside the tags CloudFormation gives the resource; the product a child is created
/// UNDER, which is the create's URI rather than a member of its body; and a product's display
/// order, which only the patch carries ([`create_apiportal_resource`] applies it there).
fn create_members(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Product => &["ApiSelectionConfiguration", "Description", "DisplayName"],
        Resource::ProductPage => &["DisplayContent"],
        Resource::Portal => &[
            "Authorization",
            "EndpointConfiguration",
            INCLUDED_PRODUCT_ARNS_PROPERTY,
            "LogoUri",
            "PortalContent",
            "RumAppMonitorName",
        ],
        Resource::ProductSharingPolicy => &[POLICY_DOCUMENT_PROPERTY],
    }
}

/// The declared properties the one call that changes a resource of this kind where it stands
/// takes, under the same member names
/// (`smithy_query(query="operation",operation="UpdateProduct,UpdateProductPage,UpdatePortal,\
/// PutProductSharingPolicy")`).
///
/// A product's display order is here and not in its create, for the reason
/// [`create_members`] records.
fn update_members(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Product => &[
            "ApiSelectionConfiguration",
            "Description",
            "DisplayName",
            DISPLAY_ORDER_PROPERTY,
        ],
        Resource::ProductPage => &["DisplayContent"],
        Resource::Portal => &[
            "Authorization",
            "EndpointConfiguration",
            INCLUDED_PRODUCT_ARNS_PROPERTY,
            "LogoUri",
            "PortalContent",
            "RumAppMonitorName",
        ],
        Resource::ProductSharingPolicy => &[POLICY_DOCUMENT_PROPERTY],
    }
}

/// The property naming the PRODUCT a page or a sharing policy belongs to, the one property of
/// either type that is the create's URI rather than a member of its body.
///
/// A declaration stating another product asks for a resource under a different product, which
/// neither call can move one to — `CreateProductPage` creates a page under the product its URI
/// names and `PutProductSharingPolicy` replaces the policy of the product its URI names — so it
/// is a replacement ([`crate::state::template::replacement_properties`] reads this rather than
/// copying it).
pub(in crate::state) const APIPORTAL_CHILD_REPLACEMENT_PROPERTIES: &[&str] =
    &[PRODUCT_ID_ATTRIBUTE];

/// The properties whose names this module spells more than once.
const TAGS_PROPERTY: &str = "Tags";
const DISPLAY_ORDER_PROPERTY: &str = "DisplayOrder";
const POLICY_DOCUMENT_PROPERTY: &str = "PolicyDocument";
const INCLUDED_PRODUCT_ARNS_PROPERTY: &str = "IncludedProductArns";

/// The calls these arms make, as that service's own model names them — stated with each call so
/// the refusal a failed resource reports carries the diagnostic that provider's own SDK words
/// ([`crate::state::provisioning::sdk_diagnostics`] keys the shape by the called operation).
const CREATE_PRODUCT: &str = "CreateProduct";
const CREATE_PRODUCT_PAGE: &str = "CreateProductPage";
const CREATE_PORTAL: &str = "CreatePortal";
const PUT_PRODUCT_SHARING_POLICY: &str = "PutProductSharingPolicy";
const UPDATE_PRODUCT: &str = "UpdateProduct";
const UPDATE_PRODUCT_PAGE: &str = "UpdateProductPage";
const UPDATE_PORTAL: &str = "UpdatePortal";

/// The URI that addresses ONE product, one page of it, its sharing policy, or one portal: the
/// `@httpLabel`s each read, patch and delete of this service binds, percent-encoded as path
/// segments.
fn product_uri(product_id: &str) -> String {
    format!("{PRODUCTS_URI}/{}", percent_encoded(product_id))
}

fn product_page_uri(product_id: &str, product_page_id: &str) -> String {
    format!(
        "{}/{PRODUCT_PAGES_SEGMENT}/{}",
        product_uri(product_id),
        percent_encoded(product_page_id)
    )
}

fn sharing_policy_uri(product_id: &str) -> String {
    format!("{}/{SHARING_POLICY_SEGMENT}", product_uri(product_id))
}

fn portal_uri(portal_id: &str) -> String {
    format!("{PORTALS_URI}/{}", percent_encoded(portal_id))
}

/// The product a CHILD declaration names, or the refusal for a declaration that names none:
/// nothing identifies the product to create the page under or to put the policy on, so the
/// resource fails instead of reporting a success about another resource.
fn declared_product_id(resource_type: &str, declared: &Value) -> Result<String, Refusal> {
    let stated = declared
        .get(PRODUCT_ID_ATTRIBUTE)
        .and_then(scalar_text)
        .unwrap_or_default();
    let product_id = named_product_id(&stated);
    if product_id.is_empty() {
        return Err(Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!("a {resource_type} names no product"),
        });
    }
    Ok(product_id.to_string())
}

/// The products a PORTAL includes, each as the ARN `includedProductArns` takes: a declaration
/// that states a product's ARN carries it through, and one that states the id inside it has the
/// ARN built around that id exactly as that service builds one ([`apiportal_product_arn`]) — the
/// one reading of which product an entry names, in the direction this member needs.
fn included_product_arns(stated: &Value, region: &str) -> Value {
    let Some(entries) = stated.as_array() else {
        return stated.clone();
    };
    Value::Array(
        entries
            .iter()
            .map(|entry| match scalar_text(entry) {
                Some(named) if !named.is_empty() && !named.contains(':') => {
                    Value::String(apiportal_product_arn(region, &named))
                }
                _ => entry.clone(),
            })
            .collect(),
    )
}

/// One declared property as the member the owning call takes it in: the same member name with
/// its initial lower-cased, at every depth the declaration nests it — except the two whose value
/// is not a document of modelled member names.
fn declared_member(
    property: &str,
    value: &Value,
    region: &str,
) -> Result<(String, Value), Refusal> {
    let member = lower_initial(property);
    let carried = match property {
        // A policy document's keys are the document's own, so it travels as the TEXT the
        // `policyDocument` member takes rather than being walked member by member.
        POLICY_DOCUMENT_PROPERTY => Value::String(attribute_text(value)),
        INCLUDED_PRODUCT_ARNS_PROPERTY => included_product_arns(value, region),
        _ => lower_camel_members(value, 0)?,
    };
    Ok((member, carried))
}

/// The request one declaration builds for a call taking `members`, with every stated property
/// carried under the member it is.
fn request_of(
    declared: &Value,
    members: &[&str],
    region: &str,
) -> Result<Map<String, Value>, Refusal> {
    let mut request = Map::new();
    for property in members {
        let Some(value) = declared.get(*property).filter(|value| !value.is_null()) else {
            continue;
        };
        let (member, carried) = declared_member(property, value, region)?;
        request.insert(member, carried);
    }
    Ok(request)
}

/// What an answered create or patch reports about the resource: the ARN that service built for it
/// — this resource's identity, which is what the type's `Ref` returns — and the id it minted.
///
/// A call that answered 2xx without either leaves nothing that addresses the resource, so it is
/// reported as a failed resource rather than recorded under an identity nothing minted.
fn minted(
    answered: &Value,
    resource: Resource,
    operation: &str,
) -> Result<Created, Refusal> {
    let (arn_member, id_member, arn_attribute, id_attribute) = match resource {
        Resource::Product => (
            PRODUCT_ARN_MEMBER,
            PRODUCT_ID_MEMBER,
            PRODUCT_ARN_ATTRIBUTE,
            PRODUCT_ID_ATTRIBUTE,
        ),
        Resource::ProductPage => (
            PRODUCT_PAGE_ARN_MEMBER,
            PRODUCT_PAGE_ID_MEMBER,
            PRODUCT_PAGE_ARN_ATTRIBUTE,
            PRODUCT_PAGE_ID_ATTRIBUTE,
        ),
        Resource::Portal => (
            PORTAL_ARN_MEMBER,
            PORTAL_ID_MEMBER,
            PORTAL_ARN_ATTRIBUTE,
            PORTAL_ID_ATTRIBUTE,
        ),
        // A sharing policy mints nothing: its identity is the product it is on, which the
        // caller already holds ([`sharing_policy_created`]).
        Resource::ProductSharingPolicy => {
            return Err(Refusal {
                code: UNIDENTIFIED_FAILURE.to_string(),
                message: format!("API Portal mints no identity for {operation}"),
            })
        }
    };
    let arn = apiportal_answered(answered, arn_member, operation)?;
    let id = apiportal_answered(answered, id_member, operation)?;
    let mut attributes = BTreeMap::new();
    attributes.insert(arn_attribute.to_string(), arn.clone());
    attributes.insert(id_attribute.to_string(), id);
    attributes.extend(reported_values(resource, answered));
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// One value an API Portal call answered, or the failure a call that answered 2xx WITHOUT it is
/// reported as: nothing addresses the resource without it, so it is never recorded with an
/// identity nothing minted.
fn apiportal_answered(answered: &Value, member: &str, operation: &str) -> Result<String, Refusal> {
    answered
        .get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("API Portal answered {operation} without a {member}"),
        })
}

/// What a sharing policy's put leaves the stack publishing: the product the policy is on, which
/// is this resource's whole identity — `PutProductSharingPolicy` answers no document at all.
fn sharing_policy_created(product_id: &str) -> Created {
    Created {
        physical_resource_id: Some(product_id.to_string()),
        attributes: BTreeMap::from([(
            PRODUCT_ID_ATTRIBUTE.to_string(),
            product_id.to_string(),
        )]),
    }
}

/// Create the API Portal resource one of these types declares, in that service itself — so a
/// client that deployed the stack finds it in that service's own `GetProduct`, `GetProductPage`,
/// `GetPortal` or `GetProductSharingPolicy`, under the id that service minted.
///
/// Everything the declaration states is resolved by that service exactly as it is for a client's
/// own call: a page whose product it holds none of, a portal including a product ARN it resolves
/// to nothing, a sharing policy whose document is not a policy, a selection configuration its own
/// rule rejects — each is that service's refusal, which fails the resource and rolls the stack
/// back rather than publishing an identity for a resource nothing holds.
pub(super) async fn create_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, published_properties(resource_kind))?;
    let mut request = request_of(&resource.properties, create_members(resource_kind), region)?;
    // Every create of this service takes a tag map of its own, so a resource a stack creates
    // carries the tags CloudFormation gives it beside the ones its declaration asks for — the
    // set a client then reads back with `ListTagsForResource`.
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let body = Value::Object(request);
    match resource_kind {
        Resource::Product => {
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                CREATE_PRODUCT,
                "POST",
                PRODUCTS_URI,
                Some(&body),
            )
            .await?;
            let created = minted(&answered, resource_kind, CREATE_PRODUCT)?;
            // The DISPLAY ORDER is the one property the create takes no member for, so a
            // declaration stating one is applied by the patch that does right after it.
            applied_display_order(ctx, region, resource, created).await
        }
        Resource::ProductPage => {
            let product_id = declared_product_id(&resource.resource_type, &resource.properties)?;
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                CREATE_PRODUCT_PAGE,
                "POST",
                &format!("{}/{PRODUCT_PAGES_SEGMENT}", product_uri(&product_id)),
                Some(&body),
            )
            .await?;
            minted(&answered, resource_kind, CREATE_PRODUCT_PAGE)
        }
        Resource::Portal => {
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                CREATE_PORTAL,
                "POST",
                PORTALS_URI,
                Some(&body),
            )
            .await?;
            minted(&answered, resource_kind, CREATE_PORTAL)
        }
        Resource::ProductSharingPolicy => {
            let product_id = declared_product_id(&resource.resource_type, &resource.properties)?;
            call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                PUT_PRODUCT_SHARING_POLICY,
                "PUT",
                &sharing_policy_uri(&product_id),
                Some(&body),
            )
            .await?;
            Ok(sharing_policy_created(&product_id))
        }
    }
}

/// The product the create just made, with a declared DISPLAY ORDER applied to it by the patch
/// that carries it. A declaration stating none asks for nothing more and is answered as it
/// stands.
async fn applied_display_order(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    created: Created,
) -> Result<Created, Refusal> {
    let Some(display_order) = resource
        .properties
        .get(DISPLAY_ORDER_PROPERTY)
        .filter(|value| !value.is_null())
    else {
        return Ok(created);
    };
    let product_id = created
        .attributes
        .get(PRODUCT_ID_ATTRIBUTE)
        .cloned()
        .unwrap_or_default();
    if product_id.is_empty() {
        return Ok(created);
    }
    let mut patch = Map::new();
    patch.insert(
        lower_initial(DISPLAY_ORDER_PROPERTY),
        lower_camel_members(display_order, 0)?,
    );
    call_rest_json_named(
        ctx,
        APIPORTAL_SIGNING_NAME,
        region,
        UPDATE_PRODUCT,
        "PATCH",
        &product_uri(&product_id),
        Some(&Value::Object(patch)),
    )
    .await?;
    Ok(created)
}

/// Apply a changed declaration to the API Portal resource the stack created, through the one call
/// of that service that changes a resource of that kind where it stands: `UpdateProduct`,
/// `UpdateProductPage`, `UpdatePortal`, or another `PutProductSharingPolicy`, which "creates or
/// replaces the sharing policy of a product".
///
/// A declaration restating none of the members that call takes asks for nothing this call can
/// apply, so nothing is called and the resource stays as it is, carrying the values it already
/// publishes.
pub(super) async fn update_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        published_properties(resource_kind),
    )?;
    let held = Created::attributes(carried_attributes(resource_kind, resource));
    let request = request_of(declared, update_members(resource_kind), region)?;
    if request.is_empty() {
        return Ok(held);
    }
    let body = Value::Object(request);
    let identity = &resource.physical_resource_id;
    match resource_kind {
        Resource::Product => {
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                UPDATE_PRODUCT,
                "PATCH",
                &product_uri(named_product_id(identity)),
                Some(&body),
            )
            .await?;
            minted(&answered, resource_kind, UPDATE_PRODUCT)
        }
        Resource::ProductPage => {
            let (product_id, page_id) = addressed_page(resource)?;
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                UPDATE_PRODUCT_PAGE,
                "PATCH",
                &product_page_uri(&product_id, &page_id),
                Some(&body),
            )
            .await?;
            minted(&answered, resource_kind, UPDATE_PRODUCT_PAGE)
        }
        Resource::Portal => {
            let answered = call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                UPDATE_PORTAL,
                "PATCH",
                &portal_uri(named_portal_id(identity)),
                Some(&body),
            )
            .await?;
            minted(&answered, resource_kind, UPDATE_PORTAL)
        }
        Resource::ProductSharingPolicy => {
            let product_id = named_product_id(identity).to_string();
            call_rest_json_named(
                ctx,
                APIPORTAL_SIGNING_NAME,
                region,
                PUT_PRODUCT_SHARING_POLICY,
                "PUT",
                &sharing_policy_uri(&product_id),
                Some(&body),
            )
            .await?;
            Ok(sharing_policy_created(&product_id))
        }
    }
}

/// The attributes this type publishes, for an update that asked the owning service for nothing:
/// the ones the resource already carries, so a `Fn::GetAtt` on any of them resolves to the same
/// value as before.
fn carried_attributes(resource: Resource, record: &StoredResource) -> BTreeMap<String, String> {
    published_attributes(resource)
        .iter()
        .filter_map(|attribute| {
            record
                .attributes
                .get(*attribute)
                .map(|held| ((*attribute).to_string(), held.clone()))
        })
        .collect()
}

/// The page a record addresses, as the pair every call on a page takes. A record whose identity
/// carries no such resource path names no page, so its operation fails rather than reporting a
/// success about another resource.
fn addressed_page(resource: &StoredResource) -> Result<(String, String), Refusal> {
    match named_product_page(&resource.physical_resource_id) {
        Some((product_id, page_id)) => Ok((product_id.to_string(), page_id.to_string())),
        None => Err(Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "the identity recorded for this {} names no product page",
                resource.resource_type
            ),
        }),
    }
}

/// Delete the API Portal resource a stack created, addressed the way every call of that service
/// on it is. One that service no longer holds (`ResourceNotFoundException`, judged on the CODE)
/// is already in the state the delete asks for.
pub(super) async fn delete_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let identity = &resource.physical_resource_id;
    let uri = match resource_kind {
        Resource::Product => product_uri(named_product_id(identity)),
        Resource::ProductPage => {
            let (product_id, page_id) = addressed_page(resource)?;
            product_page_uri(&product_id, &page_id)
        }
        Resource::Portal => portal_uri(named_portal_id(identity)),
        Resource::ProductSharingPolicy => sharing_policy_uri(named_product_id(identity)),
    };
    match call_rest_json(ctx, APIPORTAL_SIGNING_NAME, region, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == APIPORTAL_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as API Portal reports it, for drift detection: that service's own
/// read, by the same handle the delete addresses it by. One it no longer holds
/// (`ResourceNotFoundException`) was deleted.
///
/// The properties it reports as SCALARS are the ones compared — a product's display name and
/// description, a portal's logo URI and RUM app monitor, a policy's document — while a page's
/// content and a portal's own content, authorization and endpoint configuration are STRUCTURES on
/// the wire and so take no part in the comparison, the position every arm whose property is not a
/// scalar is in, and what `super::drift` documents.
pub(super) async fn describe_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identity = &resource.physical_resource_id;
    let (uri, members): (String, &[(&str, &str)]) = match resource_kind {
        Resource::Product => (
            product_uri(named_product_id(identity)),
            &[("Description", "description"), ("DisplayName", "displayName")],
        ),
        Resource::ProductPage => {
            let (product_id, page_id) = addressed_page(resource)?;
            (product_page_uri(&product_id, &page_id), &[])
        }
        Resource::Portal => (
            portal_uri(named_portal_id(identity)),
            &[
                ("LogoUri", "logoUri"),
                ("RumAppMonitorName", "rumAppMonitorName"),
            ],
        ),
        Resource::ProductSharingPolicy => (
            sharing_policy_uri(named_product_id(identity)),
            &[(POLICY_DOCUMENT_PROPERTY, "policyDocument")],
        ),
    };
    match read_apiportal_resource(ctx, region, &uri).await? {
        Some(reported) => Ok(Some(reported_as_properties(&reported, members))),
        None => Ok(None),
    }
}

/// What API Portal answers about one resource, or `None` for one it does not hold — the one read
/// this module makes, shared by the drift report and the re-tagging so both judge the same
/// record.
async fn read_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    uri: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json(ctx, APIPORTAL_SIGNING_NAME, region, "GET", uri, None).await {
        Ok(answer) => Ok(Some(answer)),
        Err(refusal) if refusal.code == APIPORTAL_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The ARN API Portal's tag plane addresses one of these resources by: the resource's own ARN,
/// which is this record's physical id for the three minted resources, and the product's ARN with
/// the policy's own segment under it for a sharing policy — the form that service's own tagging
/// surface resolves.
fn tagged_arn(resource: Resource, record: &StoredResource, region: &str) -> String {
    let identity = &record.physical_resource_id;
    match resource {
        Resource::ProductSharingPolicy => format!(
            "{}/{SHARING_POLICY_SEGMENT}",
            apiportal_product_arn(region, named_product_id(identity))
        ),
        _ => identity.clone(),
    }
}

/// Bring the tags of the API Portal resource a record names to the ones this deployment gives it,
/// through that service's own `TagResource` and `UntagResource`.
///
/// Each create's `tags` map applies to the resource that call creates and to no resource that
/// already exists, and no update of this service carries a tag member at all — so this is the one
/// place the set a resource is to end up carrying, the stack's own tags included, is reconciled.
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]), the same set the create applied, so a key outside it is one this deployment no
/// longer gives the resource and is removed, and one in it with another value is re-valued. Where
/// the two sets already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a resource that service no longer holds has no tags to reconcile.
pub(super) async fn retag_apiportal_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let arn = tagged_arn(resource_kind, resource, region);
    if arn.is_empty() {
        return Ok(());
    }
    let addressed = format!("{TAGS_URI}/{}", percent_encoded(&arn));
    let Some(reported) = read_apiportal_resource(ctx, region, &addressed).await? else {
        return Ok(());
    };
    let held = reported_tag_map(&reported, TAGS_MEMBER);
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        let mut request = Map::new();
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)));
        call_rest_json(
            ctx,
            APIPORTAL_SIGNING_NAME,
            region,
            "POST",
            &addressed,
            Some(&Value::Object(request)),
        )
        .await?;
    }
    if !removed.is_empty() {
        let keys: Vec<String> = removed
            .iter()
            .map(|key| format!("{TAG_KEYS_PARAMETER}={}", percent_encoded(key)))
            .collect();
        call_rest_json(
            ctx,
            APIPORTAL_SIGNING_NAME,
            region,
            "DELETE",
            &format!("{addressed}?{}", keys.join("&")),
            None,
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The pure half of this module: which type is which resource, which URI addresses one
    //! resource, which product a value names, and which members each call carries. What a stack
    //! really creates, and what the owning service then answers for it, is pinned over both
    //! services in
    //! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
    //! apiportal_resource_provisioning.rs`.

    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_APIPORTAL_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
                 it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would deploy
    /// as declared-only, and a client that deployed it would read nothing back from the control
    /// plane that is supposed to own it.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_APIPORTAL_TYPE {
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// RULE: a resource of this service is addressed at its own collection's URI under the id
    /// that service minted, with a child nested under the product's own URI, each percent-encoded
    /// as a path segment.
    #[test]
    fn a_resource_is_addressed_by_the_id_the_service_minted() {
        let rows: &[(&str, String, &str)] = &[
            (
                "a minted product id",
                product_uri("p000000001"),
                "/products/p000000001",
            ),
            (
                "an id with a reserved character",
                product_uri("a/b"),
                "/products/a%2Fb",
            ),
            (
                "one page of a product",
                product_page_uri("p000000001", "pg00000001"),
                "/products/p000000001/productpages/pg00000001",
            ),
            (
                "the sharing policy of a product",
                sharing_policy_uri("p000000001"),
                "/products/p000000001/sharingpolicy",
            ),
            (
                "a minted portal id",
                portal_uri("pt00000001"),
                "/portals/pt00000001",
            ),
        ];
        for (case, uri, expected) in rows {
            assert_eq!(
                uri, expected,
                "case {case:?}: expected the uri {expected:?}, got {uri:?}"
            );
        }
    }

    /// RULE: the product a child declaration names is the same product whether it is stated as
    /// the id every URI of that service takes or as the ARN the product's own `Ref` returns — the
    /// id inside that ARN — and a value naming no product names none.
    #[test]
    fn the_named_product_is_read_from_either_form() {
        let rows: &[(&str, &str)] = &[
            ("p000000001", "p000000001"),
            (
                "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
                "p000000001",
            ),
            (
                "arn:aws-cn:apiportal:cn-north-1:000000000000:products/zz9999zzzz",
                "zz9999zzzz",
            ),
            (
                "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/pg1",
                "p000000001",
            ),
            ("", ""),
        ];
        for (stated, expected) in rows {
            let read = named_product_id(stated);
            assert_eq!(
                read, *expected,
                "case {stated:?}: expected the product id {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a page is addressed by the two ids inside the ARN it is recorded under, and an
    /// identity carrying no such resource path names no page.
    #[test]
    fn a_page_is_addressed_by_the_ids_inside_its_arn() {
        let rows: &[(&str, Option<(&str, &str)>)] = &[
            (
                "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/pg00000001",
                Some(("p000000001", "pg00000001")),
            ),
            (
                "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/apipages/ap00000001",
                None,
            ),
            (
                "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
                None,
            ),
            ("pg00000001", None),
            ("", None),
        ];
        for (identity, expected) in rows {
            let read = named_product_page(identity);
            assert_eq!(
                read, *expected,
                "case {identity:?}: expected the page {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: every ARN this family publishes is built the way the owning service builds one —
    /// the collection its URIs address, then the id, with a page nested under its product.
    #[test]
    fn every_arn_is_built_the_way_that_service_builds_one() {
        let region = "us-west-2";
        let product = apiportal_product_arn(region, "p000000001");
        let page = apiportal_product_page_arn(region, "p000000001", "pg00000001");
        let portal = apiportal_portal_arn(region, "pt00000001");
        let rows: &[(&str, &str, &str)] = &[
            ("the product", &product, ":apiportal:us-west-2:"),
            ("one of its pages", &page, "/productpages/pg00000001"),
            ("the portal", &portal, ":portals/pt00000001"),
        ];
        for (case, arn, expected) in rows {
            assert!(
                arn.contains(expected),
                "case {case:?}: expected an ARN carrying {expected:?}, got {arn:?}"
            );
        }
        assert_eq!(
            named_product_id(&product),
            "p000000001",
            "case \"the product ARN round-trips\": expected the minted id, got {:?}",
            named_product_id(&product)
        );
        assert_eq!(
            named_product_page(&page),
            Some(("p000000001", "pg00000001")),
            "case \"the page ARN round-trips\": expected both minted ids, got {:?}",
            named_product_page(&page)
        );
    }

    /// RULE: every property a declaration states reaches the owning call as the member of the
    /// same name with its initial lower-cased, at every depth — with a policy DOCUMENT carried as
    /// the text that member takes and each included product as the ARN `CreatePortal` takes.
    #[test]
    fn the_request_carries_every_property_as_its_own_member() {
        let region = "us-west-2";
        let rows: &[(&str, Resource, Value, Value)] = &[
            (
                "a product",
                Resource::Product,
                ::serde_json::json!({
                    "DisplayName": "Orders",
                    "Description": "the orders product",
                    "ApiSelectionConfiguration": { "ApiSelectionMode": "CUSTOM" },
                    "DisplayOrder": { "ProductPageArns": [] },
                    "Tags": { "Team": "payments" }
                }),
                ::serde_json::json!({
                    "displayName": "Orders",
                    "description": "the orders product",
                    "apiSelectionConfiguration": { "apiSelectionMode": "CUSTOM" }
                }),
            ),
            (
                "a product page",
                Resource::ProductPage,
                ::serde_json::json!({
                    "ProductId": "p000000001",
                    "DisplayContent": { "Title": "Overview", "Body": "# Overview" }
                }),
                ::serde_json::json!({
                    "displayContent": { "title": "Overview", "body": "# Overview" }
                }),
            ),
            (
                "a portal including a product by ARN and another by id",
                Resource::Portal,
                ::serde_json::json!({
                    "PortalContent": { "DisplayName": "Developer portal" },
                    "IncludedProductArns": [
                        "arn:aws:apiportal:us-west-2:000000000000:products/p000000002",
                        "p000000001"
                    ]
                }),
                ::serde_json::json!({
                    "portalContent": { "displayName": "Developer portal" },
                    "includedProductArns": [
                        "arn:aws:apiportal:us-west-2:000000000000:products/p000000002",
                        ::emulator_server::emulator_arn("apiportal", "us-west-2", "products/p000000001")
                    ]
                }),
            ),
            (
                "a sharing policy",
                Resource::ProductSharingPolicy,
                ::serde_json::json!({
                    "ProductId": "p000000001",
                    "PolicyDocument": "{\"Version\":\"2012-10-17\"}"
                }),
                ::serde_json::json!({
                    "policyDocument": "{\"Version\":\"2012-10-17\"}"
                }),
            ),
        ];
        for (case, resource, declared, expected) in rows {
            let request = Value::Object(
                request_of(declared, create_members(*resource), region)
                    .expect("a readable declaration"),
            );
            assert_eq!(
                &request, expected,
                "case {case:?}: expected the members the create takes ({expected}), got {request}"
            );
        }
    }

    /// RULE: a policy a template writes as a DOCUMENT reaches `policyDocument` as that
    /// document's own JSON text — the member is text on the wire — so the policy the product
    /// ends up carrying is the one the declaration described.
    #[test]
    fn a_declared_policy_document_is_carried_as_its_text() {
        let declared = ::serde_json::json!({
            "PolicyDocument": { "Version": "2012-10-17", "Statement": [] }
        });
        let request = request_of(&declared, create_members(Resource::ProductSharingPolicy), "us-west-2")
            .expect("a readable declaration");
        let carried = request
            .get("policyDocument")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let read: Value = ::serde_json::from_str(&carried).unwrap_or(Value::Null);
        assert_eq!(
            read,
            declared["PolicyDocument"],
            "case \"a policy written as a document\": expected the declared document as text, \
             got {carried:?}"
        );
    }

    /// RULE: a sharing policy mints no identity of its own — the product it is on IS its
    /// identity, and the one value it publishes.
    #[test]
    fn a_sharing_policy_is_identified_by_its_product() {
        let created = sharing_policy_created("p000000001");
        assert_eq!(
            created.physical_resource_id.as_deref(),
            Some("p000000001"),
            "case \"the policy's identity\": expected the product id, got {:?}",
            created.physical_resource_id
        );
        let published: Vec<String> = created.attributes.keys().cloned().collect();
        assert_eq!(
            published,
            vec![PRODUCT_ID_ATTRIBUTE.to_string()],
            "case \"the policy's published values\": expected the product it is on, got \
             {published:?}"
        );
    }
}
