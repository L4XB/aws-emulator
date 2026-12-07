// SPDX-License-Identifier: CC0-1.0

//! AWS Service Catalog's CATALOGUE plane: the portfolio an `AWS::ServiceCatalog::Portfolio`
//! declares, the product an `AWS::ServiceCatalog::CloudFormationProduct` declares and the
//! membership of the one in the other an `AWS::ServiceCatalog::PortfolioProductAssociation`
//! declares. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! The GOVERNANCE plane built on top of these three — the constraints a portfolio puts on a
//! product ([`super::service_catalog_constraints`]) and the self-service actions a product
//! version offers ([`super::service_catalog_service_actions`]) — reaches that service through
//! the wire identity and the call helper this file owns, so every `AWS::ServiceCatalog::*` arm
//! speaks to that control plane in one way.
//!
//! ## Why the resources are really created
//!
//! `CreatePortfolio` takes the portfolio's display name, its provider and its tags, takes no
//! identifier at all and answers the `PortfolioDetail` Service Catalog MINTED — whose `Id` is
//! the `port-…` handle `DescribePortfolio`, `UpdatePortfolio`, `DeletePortfolio`,
//! `AssociateProductWithPortfolio` and every constraint of that portfolio address it by.
//! `CreateProduct` is in the same position: it answers the `prod-…` product id and the
//! `pa-…` id of the first version it minted. So each create's own answer is the resource's
//! physical id, replacing the stand-in the naming rules computed, and
//! [`super::super::template::identity_is_service_assigned`] names both types.
//!
//! An ASSOCIATION is neither: `AssociateProductWithPortfolio` takes the two ids and mints
//! nothing, so what identifies it is the pair it binds — the composite identity that type's
//! `Ref` returns ([`super::super::template::composite_identity_properties`]).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value. A product version's `Info` must name a template
//! source Service Catalog accepts, a portfolio's display name must be inside that service's
//! own bounds, and an association must name a portfolio and a product that exist — so a
//! declaration outside one of them is refused BY that service, and that refusal is what fails
//! the resource and rolls the stack back.

use super::*;

/// AWS Service Catalog's signing name, from its model (`sigv4Name: servicecatalog`, which is
/// also its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its RPC wire names the
/// service by (the service shape `AWS242ServiceCatalogService`). It speaks `awsJson1_1`, so
/// every call of this family rides on that one in-process JSON-RPC wire under that target.
pub(in crate::state) const SERVICE_CATALOG_SIGNING_NAME: &str = "servicecatalog";
pub(in crate::state) const SERVICE_CATALOG_TARGET_PREFIX: &str = "AWS242ServiceCatalogService";

/// The error code Service Catalog answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 400 of every read, update and delete of this
/// family): a delete reads it as the state the delete asks for, and a read as the resource
/// being gone.
pub(super) const SERVICE_CATALOG_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The three resource types this file's arms serve, as a template declares them.
pub(in crate::state) const SERVICECATALOG_PORTFOLIO: &str = "AWS::ServiceCatalog::Portfolio";
pub(in crate::state) const SERVICECATALOG_CLOUDFORMATION_PRODUCT: &str =
    "AWS::ServiceCatalog::CloudFormationProduct";
pub(in crate::state) const SERVICECATALOG_PORTFOLIO_PRODUCT_ASSOCIATION: &str =
    "AWS::ServiceCatalog::PortfolioProductAssociation";

/// The operations this file calls, as that service's own model names them.
const CREATE_PORTFOLIO: &str = "CreatePortfolio";
const UPDATE_PORTFOLIO: &str = "UpdatePortfolio";
const DELETE_PORTFOLIO: &str = "DeletePortfolio";
const DESCRIBE_PORTFOLIO: &str = "DescribePortfolio";
const CREATE_PRODUCT: &str = "CreateProduct";
const UPDATE_PRODUCT: &str = "UpdateProduct";
const DELETE_PRODUCT: &str = "DeleteProduct";
const DESCRIBE_PRODUCT_AS_ADMIN: &str = "DescribeProductAsAdmin";
const ASSOCIATE_PRODUCT_WITH_PORTFOLIO: &str = "AssociateProductWithPortfolio";
const DISASSOCIATE_PRODUCT_FROM_PORTFOLIO: &str = "DisassociateProductFromPortfolio";
const LIST_PORTFOLIOS_FOR_PRODUCT: &str = "ListPortfoliosForProduct";

/// The two members that address a resource of this family and the pair an association binds.
pub(super) const ID_MEMBER: &str = "Id";
pub(super) const PORTFOLIO_ID_MEMBER: &str = "PortfolioId";
pub(super) const PRODUCT_ID_MEMBER: &str = "ProductId";

/// The member every create of this family carries its `@idempotencyToken` in, and the member a
/// create or an update takes its tag list in beside the keys an update removes.
pub(super) const IDEMPOTENCY_TOKEN_MEMBER: &str = "IdempotencyToken";
const TAGS_MEMBER: &str = "Tags";
const ADD_TAGS_MEMBER: &str = "AddTags";
const REMOVE_TAGS_MEMBER: &str = "RemoveTags";

/// How many characters the `@idempotencyToken` this family sends carries, inside that member's
/// own `@length` 1..128 and its `^[a-zA-Z0-9][a-zA-Z0-9_-]*$` pattern (lowercase hexadecimal
/// satisfies both).
pub(super) const IDEMPOTENCY_TOKEN_CHARS: usize = 32;

/// The members a read of a portfolio reports it under, and the one the product reads report the
/// product's own view summary under.
const PORTFOLIO_DETAIL_MEMBER: &str = "PortfolioDetail";
const PRODUCT_VIEW_DETAIL_MEMBER: &str = "ProductViewDetail";
const PRODUCT_VIEW_SUMMARY_MEMBER: &str = "ProductViewSummary";
const PROVISIONING_ARTIFACT_DETAIL_MEMBER: &str = "ProvisioningArtifactDetail";
const NAME_MEMBER: &str = "Name";
const DISPLAY_NAME_MEMBER: &str = "DisplayName";

/// The attribute an `AWS::ServiceCatalog::Portfolio` publishes: the portfolio's display name,
/// which is what Service Catalog reports as its `DisplayName`.
pub(in crate::state) const PORTFOLIO_NAME_ATTRIBUTE: &str = "PortfolioName";

/// The three attributes an `AWS::ServiceCatalog::CloudFormationProduct` publishes: the
/// product's name and the ids and names of its versions, each read off that service's own
/// report of the product the create just made.
pub(in crate::state) const PRODUCT_NAME_ATTRIBUTE: &str = "ProductName";
pub(in crate::state) const PROVISIONING_ARTIFACT_IDS_ATTRIBUTE: &str = "ProvisioningArtifactIds";
pub(in crate::state) const PROVISIONING_ARTIFACT_NAMES_ATTRIBUTE: &str =
    "ProvisioningArtifactNames";

/// Every property `AWS::ServiceCatalog::Portfolio` publishes, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it.
const PORTFOLIO_PROPERTIES: &[&str] = &[
    "AcceptLanguage",
    "Description",
    "DisplayName",
    "ProviderName",
    "Tags",
];

/// The portfolio properties that are `CreatePortfolio` members of the same name.
const PORTFOLIO_CREATE_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", "Description"),
    ("DisplayName", "DisplayName"),
    ("ProviderName", "ProviderName"),
];

/// Every property `AWS::ServiceCatalog::CloudFormationProduct` publishes.
const PRODUCT_PROPERTIES: &[&str] = &[
    "AcceptLanguage",
    "Description",
    "Distributor",
    "Name",
    "Owner",
    "ProductType",
    "ProvisioningArtifactParameters",
    "ReplaceProvisioningArtifacts",
    "SourceConnection",
    "SupportDescription",
    "SupportEmail",
    "SupportUrl",
    "Tags",
];

/// The product properties that are `CreateProduct` members of the same name. The version
/// parameters are not among them: the type publishes a LIST of them while that call takes ONE
/// ([`declared_artifact_parameters`]), and `ReplaceProvisioningArtifacts` is no member of any
/// call — it is the flag that says whether a CHANGED version list replaces the resource, which
/// is decided by [`super::super::template::replacement_properties`] rather than sent anywhere.
const PRODUCT_CREATE_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", "Description"),
    ("Distributor", "Distributor"),
    ("Name", "Name"),
    ("Owner", "Owner"),
    ("SourceConnection", "SourceConnection"),
    ("SupportDescription", "SupportDescription"),
    ("SupportEmail", "SupportEmail"),
    ("SupportUrl", "SupportUrl"),
];

/// The product properties `UpdateProduct` takes beside the `Id` it addresses a product by:
/// everything that call can change on a product that exists.
const PRODUCT_UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", "Description"),
    ("Distributor", "Distributor"),
    ("Name", "Name"),
    ("Owner", "Owner"),
    ("SourceConnection", "SourceConnection"),
    ("SupportDescription", "SupportDescription"),
    ("SupportEmail", "SupportEmail"),
    ("SupportUrl", "SupportUrl"),
];

/// The portfolio properties `UpdatePortfolio` takes beside that `Id`.
const PORTFOLIO_UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", "Description"),
    ("DisplayName", "DisplayName"),
    ("ProviderName", "ProviderName"),
];

/// Every property `AWS::ServiceCatalog::PortfolioProductAssociation` publishes.
const ASSOCIATION_PROPERTIES: &[&str] = &[
    "AcceptLanguage",
    "PortfolioId",
    "ProductId",
    "SourcePortfolioId",
];

/// The association properties that are `AssociateProductWithPortfolio` members of the same
/// name — the whole request, since the binding carries nothing else.
const ASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("PortfolioId", "PortfolioId"),
    ("ProductId", "ProductId"),
    ("SourcePortfolioId", "SourcePortfolioId"),
];

/// The members `DisassociateProductFromPortfolio` takes, which is the pair alone.
const DISASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    ("PortfolioId", "PortfolioId"),
    ("ProductId", "ProductId"),
];

/// The product type a declaration that states none asks for: `ProductType` is required by
/// `CreateProduct` and optional on the type, and a CloudFormation product IS a product whose
/// versions are CloudFormation templates — the one `ProductType` value that names them
/// (`smithy_query(query="shape",shape="ProductType")`).
const CLOUD_FORMATION_PRODUCT_TYPE: &str = "CLOUD_FORMATION_TEMPLATE";

/// Call one AWS Service Catalog operation in process, naming the operation so a refusal is
/// reported the way that service's own SDK raises it.
pub(super) async fn call_service_catalog(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    crate::state::provisioning::call_json_rpc_named(
        ctx,
        SERVICE_CATALOG_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{SERVICE_CATALOG_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

/// The `@idempotencyToken` a create of this family carries: [`IDEMPOTENCY_TOKEN_CHARS`]
/// characters derived from the resource's own computed physical id, which is a function of the
/// stack and the resource's logical id — so a retried deployment of the same declaration asks
/// for the resource the first attempt made instead of a second one.
pub(super) fn idempotency_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(
        &resource.physical_resource_id,
        IDEMPOTENCY_TOKEN_CHARS,
    )
}

/// The declared property document of a resource, as the map its members are read out of.
pub(super) fn declared_properties(resource: &StoredResource) -> Map<String, Value> {
    resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
}

/// Create the portfolio an `AWS::ServiceCatalog::Portfolio` declares, in Service Catalog
/// itself — so a client that deployed the stack reads it back through that service's own
/// `DescribePortfolio` under the `port-…` id the stack published, and every constraint,
/// product association and share of that portfolio is really about it.
///
/// The declaration IS the request ([`PORTFOLIO_CREATE_MEMBERS`]), with the tags
/// CloudFormation gives the resource beside the declaration's own as the `[{Key, Value}]`
/// list that call takes, and the `@idempotencyToken` CloudFormation supplies.
pub(super) async fn create_service_catalog_portfolio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PORTFOLIO_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, PORTFOLIO_CREATE_MEMBERS, &mut request);
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    let answered = call_service_catalog(ctx, region, CREATE_PORTFOLIO, &Value::Object(request))
        .await?;
    let detail = answered.get(PORTFOLIO_DETAIL_MEMBER);
    let id = detail
        .and_then(|detail| reported_text(detail, ID_MEMBER))
        .unwrap_or_default();
    if id.is_empty() {
        return Err(minted_nothing(resource, "portfolio"));
    }
    let mut attributes = BTreeMap::new();
    if let Some(display_name) = detail.and_then(|detail| reported_text(detail, DISPLAY_NAME_MEMBER))
    {
        attributes.insert(PORTFOLIO_NAME_ATTRIBUTE.to_string(), display_name);
    }
    Ok(Created {
        physical_resource_id: Some(id),
        attributes,
    })
}

/// Apply a changed declaration to the portfolio the stack created, through `UpdatePortfolio` —
/// the one call that changes a portfolio that exists. It takes the display name, the
/// description and the provider addressed by the id Service Catalog minted, so a changed
/// declaration of any of them reaches that portfolio rather than replacing it; its tags travel
/// separately ([`retag_service_catalog_portfolio`]).
pub(super) async fn update_service_catalog_portfolio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_declaration(resource, declared, PORTFOLIO_PROPERTIES)?;
    let mut request = Map::new();
    if let Some(properties) = declared.as_object() {
        copy_members(properties, PORTFOLIO_UPDATE_MEMBERS, &mut request);
    }
    request.insert(
        ID_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = call_service_catalog(ctx, region, UPDATE_PORTFOLIO, &Value::Object(request))
        .await?;
    let mut attributes = BTreeMap::new();
    if let Some(display_name) = answered
        .get(PORTFOLIO_DETAIL_MEMBER)
        .and_then(|detail| reported_text(detail, DISPLAY_NAME_MEMBER))
    {
        attributes.insert(PORTFOLIO_NAME_ATTRIBUTE.to_string(), display_name);
    }
    Ok(Created::attributes(attributes))
}

/// Bring the tags of the portfolio a resource record names to the ones this deployment gives
/// it, through `UpdatePortfolio`'s own `AddTags` and `RemoveTags`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates — the
/// same set the CREATE applied — so a key outside it is removed and one in it with another
/// value is re-valued. Where the two already agree nothing is called at all, which is what
/// makes this safe to ask on every deployment; a portfolio that service no longer holds has no
/// tags to reconcile.
pub(super) async fn retag_service_catalog_portfolio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(reported) =
        read_by_id(ctx, region, DESCRIBE_PORTFOLIO, &resource.physical_resource_id).await?
    else {
        return Ok(());
    };
    retag_by_update(
        ctx,
        region,
        UPDATE_PORTFOLIO,
        &resource.physical_resource_id,
        &reported,
        declared,
        propagated,
    )
    .await
}

/// Delete the portfolio a stack created, by the id it was created under — this resource's
/// physical id. One Service Catalog no longer holds is already in the state the delete asks
/// for, judged on the CODE and never on a message that carries the request's own values.
pub(super) async fn delete_service_catalog_portfolio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    delete_by_id(ctx, region, DELETE_PORTFOLIO, physical_resource_id).await
}

/// The portfolio's configuration as Service Catalog reports it, for drift detection:
/// `DescribePortfolio`'s own record, read by the id the stack published, projected onto the
/// property names the type declares those members as. One it no longer holds was deleted,
/// which is what `None` reports.
pub(super) async fn describe_service_catalog_portfolio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_by_id(ctx, region, DESCRIBE_PORTFOLIO, physical_resource_id)
            .await?
            .map(|answered| {
                let detail = answered.get(PORTFOLIO_DETAIL_MEMBER).cloned().unwrap_or(Value::Null);
                reported_as_properties(
                    &detail,
                    &[
                        ("Description", "Description"),
                        ("DisplayName", "DisplayName"),
                        ("ProviderName", "ProviderName"),
                    ],
                )
            }),
    )
}

/// Create the product an `AWS::ServiceCatalog::CloudFormationProduct` declares, in Service
/// Catalog itself — so a client reads it back through that service's own
/// `DescribeProductAsAdmin` under the `prod-…` id the stack published, with the version that
/// create minted among its provisioning artifacts.
///
/// The declaration IS the request ([`PRODUCT_CREATE_MEMBERS`]) but for three members: the
/// product TYPE, which that call requires and the type leaves optional
/// ([`CLOUD_FORMATION_PRODUCT_TYPE`]); the version parameters, which the type publishes as a
/// LIST while the call takes ONE ([`declared_artifact_parameters`]); and the tags, which
/// travel as the list that call takes.
pub(super) async fn create_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PRODUCT_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, PRODUCT_CREATE_MEMBERS, &mut request);
    request.insert(
        "ProductType".to_string(),
        Value::String(
            property(resource, "ProductType")
                .unwrap_or_else(|| CLOUD_FORMATION_PRODUCT_TYPE.to_string()),
        ),
    );
    if let Some(parameters) = declared_artifact_parameters(resource)? {
        request.insert("ProvisioningArtifactParameters".to_string(), parameters);
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    let answered =
        call_service_catalog(ctx, region, CREATE_PRODUCT, &Value::Object(request)).await?;
    let id = answered
        .get(PRODUCT_VIEW_DETAIL_MEMBER)
        .and_then(|detail| detail.get(PRODUCT_VIEW_SUMMARY_MEMBER))
        .and_then(|summary| reported_text(summary, PRODUCT_ID_MEMBER))
        .unwrap_or_default();
    if id.is_empty() {
        return Err(minted_nothing(resource, "product"));
    }
    // The version the create minted is reported beside the product, and the product's own name
    // is what its view summary carries — both read off that service's answer rather than
    // computed here, exactly as a portfolio's display name is.
    let mut attributes = BTreeMap::new();
    if let Some(name) = answered
        .get(PRODUCT_VIEW_DETAIL_MEMBER)
        .and_then(|detail| detail.get(PRODUCT_VIEW_SUMMARY_MEMBER))
        .and_then(|summary| reported_text(summary, NAME_MEMBER))
    {
        attributes.insert(PRODUCT_NAME_ATTRIBUTE.to_string(), name);
    }
    let artifact = answered.get(PROVISIONING_ARTIFACT_DETAIL_MEMBER);
    if let Some(artifact_id) = artifact.and_then(|detail| reported_text(detail, ID_MEMBER)) {
        attributes.insert(PROVISIONING_ARTIFACT_IDS_ATTRIBUTE.to_string(), artifact_id);
    }
    if let Some(artifact_name) = artifact.and_then(|detail| reported_text(detail, NAME_MEMBER)) {
        attributes.insert(
            PROVISIONING_ARTIFACT_NAMES_ATTRIBUTE.to_string(),
            artifact_name,
        );
    }
    Ok(Created {
        physical_resource_id: Some(id),
        attributes,
    })
}

/// Apply a changed declaration to the product the stack created, through `UpdateProduct` — the
/// one call that changes a product that exists. The version list is not among the members it
/// takes, which is why a declaration restating it replaces the resource
/// ([`super::super::template::replacement_properties`]) instead of reaching here.
pub(super) async fn update_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_declaration(resource, declared, PRODUCT_PROPERTIES)?;
    let mut request = Map::new();
    if let Some(properties) = declared.as_object() {
        copy_members(properties, PRODUCT_UPDATE_MEMBERS, &mut request);
    }
    request.insert(
        ID_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered =
        call_service_catalog(ctx, region, UPDATE_PRODUCT, &Value::Object(request)).await?;
    let mut attributes = BTreeMap::new();
    if let Some(name) = answered
        .get(PRODUCT_VIEW_DETAIL_MEMBER)
        .and_then(|detail| detail.get(PRODUCT_VIEW_SUMMARY_MEMBER))
        .and_then(|summary| reported_text(summary, NAME_MEMBER))
    {
        attributes.insert(PRODUCT_NAME_ATTRIBUTE.to_string(), name);
    }
    Ok(Created::attributes(attributes))
}

/// Bring the tags of the product a resource record names to the ones this deployment gives it,
/// through `UpdateProduct`'s own `AddTags` and `RemoveTags` — the same reconciliation a
/// portfolio's tags go through.
pub(super) async fn retag_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(reported) = read_product(ctx, region, &resource.physical_resource_id).await? else {
        return Ok(());
    };
    retag_by_update(
        ctx,
        region,
        UPDATE_PRODUCT,
        &resource.physical_resource_id,
        &reported,
        declared,
        propagated,
    )
    .await
}

/// Delete the product a stack created, by the id it was created under.
pub(super) async fn delete_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    delete_by_id(ctx, region, DELETE_PRODUCT, physical_resource_id).await
}

/// The product's configuration as Service Catalog reports it, for drift detection.
pub(super) async fn describe_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) = read_product(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    let summary = answered
        .get(PRODUCT_VIEW_DETAIL_MEMBER)
        .and_then(|detail| detail.get(PRODUCT_VIEW_SUMMARY_MEMBER))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(Some(reported_as_properties(
        &summary,
        &[
            ("Description", "ShortDescription"),
            ("Distributor", "Distributor"),
            ("Name", "Name"),
            ("Owner", "Owner"),
            ("ProductType", "Type"),
            ("SupportDescription", "SupportDescription"),
            ("SupportEmail", "SupportEmail"),
            ("SupportUrl", "SupportUrl"),
        ],
    )))
}

/// Put the product an `AWS::ServiceCatalog::PortfolioProductAssociation` declares into the
/// portfolio it names, through `AssociateProductWithPortfolio` — the one call that makes that
/// membership, and the whole deployment of this resource.
///
/// The identity is the PAIR it binds, which the naming rules already composed for the
/// resource, so nothing here replaces it.
pub(super) async fn associate_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ASSOCIATION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, ASSOCIATION_MEMBERS, &mut request);
    call_service_catalog(
        ctx,
        region,
        ASSOCIATE_PRODUCT_WITH_PORTFOLIO,
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Take that membership away again, by the pair the declaration states — which is this
/// resource's identity. A pair Service Catalog no longer holds is already in the state the
/// delete asks for.
pub(super) async fn disassociate_service_catalog_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, DISASSOCIATION_MEMBERS, &mut request);
    match call_service_catalog(
        ctx,
        region,
        DISASSOCIATE_PRODUCT_FROM_PORTFOLIO,
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The membership as Service Catalog reports it, for drift detection: that service publishes
/// no read of ONE association, so the binding is read out of the portfolios it reports for the
/// product the declaration names (`ListPortfoliosForProduct`). A product it no longer holds is
/// a product that is in no portfolio, which is the same answer.
pub(super) async fn describe_service_catalog_product_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let properties = declared_properties(resource);
    let product_id = properties
        .get(PRODUCT_ID_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let portfolio_id = properties
        .get(PORTFOLIO_ID_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let request = serde_json::json!({ PRODUCT_ID_MEMBER: product_id });
    let answered = match call_service_catalog(
        ctx,
        region,
        LIST_PORTFOLIOS_FOR_PRODUCT,
        &request,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let holds = match answered.get("PortfolioDetails") {
        Some(Value::Array(details)) => details
            .iter()
            .any(|detail| reported_text(detail, ID_MEMBER).as_deref() == Some(&*portfolio_id)),
        _ => false,
    };
    if !holds {
        return Ok(None);
    }
    let mut reported = Map::new();
    reported.insert(
        PORTFOLIO_ID_MEMBER.to_string(),
        Value::String(portfolio_id),
    );
    reported.insert(PRODUCT_ID_MEMBER.to_string(), Value::String(product_id));
    Ok(Some(Value::Object(reported)))
}

/// `DescribeProductAsAdmin`'s record of the product `id`, or `None` when Service Catalog holds
/// none.
async fn read_product(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    id: &str,
) -> Result<Option<Value>, Refusal> {
    read_by_id(ctx, region, DESCRIBE_PRODUCT_AS_ADMIN, id).await
}

/// One record of this family read by the `Id` member every read of it takes, or `None` for a
/// resource Service Catalog no longer holds (`ResourceNotFoundException`, judged on the CODE).
pub(super) async fn read_by_id(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ ID_MEMBER: id });
    match call_service_catalog(ctx, region, operation, &request).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// One resource of this family deleted by the `Id` member its delete takes. One Service
/// Catalog no longer holds is already in the state the delete asks for.
pub(super) async fn delete_by_id(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ ID_MEMBER: id });
    match call_service_catalog(ctx, region, operation, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Reconcile the tags of one resource of this family through the UPDATE call that owns them:
/// `AddTags` for the keys this deployment adds or re-values, `RemoveTags` for the keys it no
/// longer gives the resource. Where the two already agree nothing is called at all.
///
/// `reported` is that resource's own read, whose `Tags` member carries the held set as the
/// `[{Key, Value}]` list a declaration's own `Tags` property shares ([`declared_tags`]).
async fn retag_by_update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    id: &str,
    reported: &Value,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let held = declared_tags(reported);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if added.is_empty() && removed.is_empty() {
        return Ok(());
    }
    let mut request = Map::new();
    request.insert(ID_MEMBER.to_string(), Value::String(id.to_string()));
    if !added.is_empty() {
        request.insert(
            ADD_TAGS_MEMBER.to_string(),
            tags_as_list(&added, UPPER_CASED_TAG),
        );
    }
    if !removed.is_empty() {
        request.insert(
            REMOVE_TAGS_MEMBER.to_string(),
            Value::Array(removed.into_iter().map(Value::String).collect()),
        );
    }
    call_service_catalog(ctx, region, operation, &Value::Object(request)).await?;
    Ok(())
}

/// The ONE version parameters `CreateProduct` takes, out of the LIST the type publishes.
///
/// The type's `ProvisioningArtifactParameters` is a list of `ProvisioningArtifactProperties`
/// whose members are that shape's own, spelled identically on both sides (`Name`,
/// `Description`, `Info`, `Type`, `DisableTemplateValidation`), so one declared entry IS the
/// member — with `Info` rendered as the map that member takes. A declaration naming MORE than
/// one version asks for versions beyond the product's first, which only Service Catalog's own
/// `CreateProvisioningArtifact` makes and this emulator does not serve yet, so it is REFUSED
/// rather than deployed as a product with fewer versions than it asked for.
fn declared_artifact_parameters(resource: &StoredResource) -> Result<Option<Value>, Refusal> {
    let declared = match resource.properties.get("ProvisioningArtifactParameters") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(entries)) if entries.is_empty() => return Ok(None),
        Some(Value::Array(entries)) if entries.len() > 1 => {
            return Err(Refusal {
                code: NOT_IMPLEMENTED.to_string(),
                message: format!(
                    "this emulator creates only the first ProvisioningArtifactParameters entry \
                     of {}",
                    resource.resource_type
                ),
            })
        }
        Some(Value::Array(entries)) => entries[0].clone(),
        Some(single) => single.clone(),
    };
    let Some(members) = declared.as_object() else {
        return Ok(Some(declared));
    };
    let mut parameters = members.clone();
    // `Info` is a `Json` property, so a template may write it as the document itself; the
    // member is a MAP of string to string, which is the document with every value as its own
    // text.
    if let Some(info) = members.get("Info") {
        parameters.insert("Info".to_string(), info_as_map(info));
    }
    Ok(Some(Value::Object(parameters)))
}

/// One declared `Info` document as the `map<string, string>` that member takes: each key kept
/// as written, each value as the text it states ([`attribute_text`], the one spelling rule a
/// scalar reaches a string-valued member through). A value that is not an object is passed
/// through as it came, so Service Catalog's own validation is what refuses it.
fn info_as_map(declared: &Value) -> Value {
    match declared {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(attribute_text(value))))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The refusal for a declared property no arm of this family carries onto the owning API,
/// checked against the NEW declaration of an UPDATE — the same check the create makes.
pub(super) fn refuse_unmapped_declaration(
    resource: &StoredResource,
    declared: &Value,
    mapped: &[&str],
) -> Result<(), Refusal> {
    match declared
        .as_object()
        .and_then(|properties| unmapped_property(properties, mapped))
    {
        Some(property) => Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {}",
                resource.resource_type
            ),
        }),
        None => Ok(()),
    }
}

/// The failure for a create Service Catalog answered without the identifier it MINTS: there
/// would be no handle a client could call that service with, and nothing for the stack to
/// publish, so this is a failed create rather than a created resource.
pub(super) fn minted_nothing(resource: &StoredResource, kind: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the Service Catalog control plane answered a created {kind} without an \
             identifier for {}",
            resource.logical_id
        ),
    }
}
