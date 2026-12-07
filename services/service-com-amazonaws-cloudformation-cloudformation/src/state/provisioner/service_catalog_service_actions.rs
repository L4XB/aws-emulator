// SPDX-License-Identifier: CC0-1.0

//! AWS Service Catalog's SELF-SERVICE ACTIONS: the action an
//! `AWS::ServiceCatalog::ServiceAction` declares and the binding of one to a product version
//! an `AWS::ServiceCatalog::ServiceActionAssociation` declares. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`, over the wire identity
//! [`super::service_catalog`] owns.
//!
//! ## Why the resources are really created
//!
//! `CreateServiceAction` takes the action's name, its definition type and the definition map,
//! takes no identifier at all and answers the `ServiceActionDetail` Service Catalog MINTED —
//! whose summary carries the `act-…` id `DescribeServiceAction`, `UpdateServiceAction`,
//! `DeleteServiceAction` and every association of that action address it by. So that id is
//! the resource's physical id, replacing the stand-in the naming rules computed, and
//! [`super::super::template::identity_is_service_assigned`] names the type.
//!
//! An ASSOCIATION is no resource of that service's own:
//! `AssociateServiceActionWithProvisioningArtifact` takes the product, the version and the
//! action and mints nothing, so what identifies it is the TRIPLE it binds — the composite
//! identity that type's `Ref` returns
//! ([`super::super::template::composite_identity_properties`]).
//!
//! ## The definition
//!
//! The type publishes `Definition` as a LIST of `{Key, Value}` pairs while
//! `CreateServiceAction$Definition` is a `ServiceActionDefinitionMap` — a map keyed by the
//! `ServiceActionDefinitionKey` values that shape admits — so the declared list is read as
//! that map ([`definition_map`]). Which keys are admitted, and what each one means, is
//! Service Catalog's own rule, so a declaration naming one outside the set is refused BY that
//! service rather than guessed at here.

use super::service_catalog::{
    call_service_catalog, declared_properties, idempotency_token, minted_nothing, read_by_id,
    refuse_unmapped_declaration, ID_MEMBER, IDEMPOTENCY_TOKEN_MEMBER, PRODUCT_ID_MEMBER,
};
use super::*;

/// The two resource types this file's arms serve, as a template declares them.
pub(in crate::state) const SERVICECATALOG_SERVICE_ACTION: &str =
    "AWS::ServiceCatalog::ServiceAction";
pub(in crate::state) const SERVICECATALOG_SERVICE_ACTION_ASSOCIATION: &str =
    "AWS::ServiceCatalog::ServiceActionAssociation";

/// The three properties an association binds, which are the parts of its composite identity —
/// the triple every call about one takes, in the order that type's schema states them.
pub(in crate::state) const SERVICE_ACTION_ASSOCIATION_IDENTITY: &[&str] =
    &["ProductId", "ProvisioningArtifactId", "ServiceActionId"];

/// The operations this file calls, as that service's own model names them.
const CREATE_SERVICE_ACTION: &str = "CreateServiceAction";
const UPDATE_SERVICE_ACTION: &str = "UpdateServiceAction";
const DELETE_SERVICE_ACTION: &str = "DeleteServiceAction";
const DESCRIBE_SERVICE_ACTION: &str = "DescribeServiceAction";
const ASSOCIATE_SERVICE_ACTION: &str = "AssociateServiceActionWithProvisioningArtifact";
const DISASSOCIATE_SERVICE_ACTION: &str = "DisassociateServiceActionFromProvisioningArtifact";
const LIST_SERVICE_ACTIONS_FOR_PROVISIONING_ARTIFACT: &str =
    "ListServiceActionsForProvisioningArtifact";

/// The members a read of an action answers its record and its summary under, and the member
/// the definition travels in.
const SERVICE_ACTION_DETAIL_MEMBER: &str = "ServiceActionDetail";
const SERVICE_ACTION_SUMMARY_MEMBER: &str = "ServiceActionSummary";
const SERVICE_ACTION_SUMMARIES_MEMBER: &str = "ServiceActionSummaries";
const DEFINITION_MEMBER: &str = "Definition";
const SERVICE_ACTION_ID_MEMBER: &str = "ServiceActionId";
const PROVISIONING_ARTIFACT_ID_MEMBER: &str = "ProvisioningArtifactId";

/// Every property `AWS::ServiceCatalog::ServiceAction` publishes, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it.
const SERVICE_ACTION_PROPERTIES: &[&str] = &[
    "AcceptLanguage",
    "Definition",
    "DefinitionType",
    "Description",
    "Name",
];

/// The action properties that are `CreateServiceAction` members of the same name. The
/// definition is not among them: the type publishes it as a LIST while that member is a MAP
/// ([`definition_map`]).
const SERVICE_ACTION_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("DefinitionType", "DefinitionType"),
    ("Description", "Description"),
    ("Name", "Name"),
];

/// The action properties `UpdateServiceAction` takes beside the `Id` it addresses an action
/// by: everything that call can change on an action that exists. The definition TYPE is not
/// among them, which is why a declaration restating it replaces the resource
/// ([`super::super::template::replacement_properties`]) instead of reaching here.
const SERVICE_ACTION_UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", "Description"),
    ("Name", "Name"),
];

/// Every property `AWS::ServiceCatalog::ServiceActionAssociation` publishes, which is the
/// triple it binds and nothing else.
const ASSOCIATION_PROPERTIES: &[&str] =
    &["ProductId", "ProvisioningArtifactId", "ServiceActionId"];

/// The association properties that are members of the same name on both the associate and the
/// disassociate — the whole request either way.
const ASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    ("ProductId", PRODUCT_ID_MEMBER),
    ("ProvisioningArtifactId", PROVISIONING_ARTIFACT_ID_MEMBER),
    ("ServiceActionId", SERVICE_ACTION_ID_MEMBER),
];

/// Create the self-service action an `AWS::ServiceCatalog::ServiceAction` declares, in Service
/// Catalog itself — so a client that deployed the stack reads it back through that service's
/// own `DescribeServiceAction` under the `act-…` id the stack published and finds it in
/// `ListServiceActions`.
pub(super) async fn create_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, SERVICE_ACTION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, SERVICE_ACTION_MEMBERS, &mut request);
    request.insert(
        DEFINITION_MEMBER.to_string(),
        definition_map(properties.get(DEFINITION_MEMBER)),
    );
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    let answered =
        call_service_catalog(ctx, region, CREATE_SERVICE_ACTION, &Value::Object(request)).await?;
    let id = reported_action_id(&answered).unwrap_or_default();
    if id.is_empty() {
        return Err(minted_nothing(resource, "self-service action"));
    }
    Ok(Created {
        physical_resource_id: Some(id),
        attributes: BTreeMap::new(),
    })
}

/// Apply a changed declaration to the action the stack created, through
/// `UpdateServiceAction` — the one call that changes an action that exists. It takes the
/// name, the description and the definition addressed by the id Service Catalog minted.
pub(super) async fn update_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_declaration(resource, declared, SERVICE_ACTION_PROPERTIES)?;
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, SERVICE_ACTION_UPDATE_MEMBERS, &mut request);
    request.insert(
        ID_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    request.insert(
        DEFINITION_MEMBER.to_string(),
        definition_map(properties.get(DEFINITION_MEMBER)),
    );
    call_service_catalog(ctx, region, UPDATE_SERVICE_ACTION, &Value::Object(request)).await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Delete the action a stack created, by the id it was created under — this resource's
/// physical id. One Service Catalog no longer holds is already in the state the delete asks
/// for.
pub(super) async fn delete_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    super::service_catalog::delete_by_id(ctx, region, DELETE_SERVICE_ACTION, physical_resource_id)
        .await
}

/// The action's configuration as Service Catalog reports it, for drift detection:
/// `DescribeServiceAction`'s own record, read by the id the stack published, projected onto
/// the property names the type declares those members as. The DEFINITION is reported as the
/// `{Key, Value}` list the type states it in ([`definition_list`]).
pub(super) async fn describe_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) =
        read_by_id(ctx, region, DESCRIBE_SERVICE_ACTION, physical_resource_id).await?
    else {
        return Ok(None);
    };
    let detail = answered.get(SERVICE_ACTION_DETAIL_MEMBER);
    let summary = detail
        .and_then(|detail| detail.get(SERVICE_ACTION_SUMMARY_MEMBER))
        .cloned()
        .unwrap_or(Value::Null);
    let mut properties = match reported_as_properties(
        &summary,
        &[
            ("DefinitionType", "DefinitionType"),
            ("Description", "Description"),
            ("Name", "Name"),
        ],
    ) {
        Value::Object(properties) => properties,
        _ => Map::new(),
    };
    if let Some(definition) = detail.and_then(|detail| detail.get(DEFINITION_MEMBER)) {
        properties.insert(DEFINITION_MEMBER.to_string(), definition_list(definition));
    }
    Ok(Some(Value::Object(properties)))
}

/// Bind the action an `AWS::ServiceCatalog::ServiceActionAssociation` declares to the product
/// version it names, through `AssociateServiceActionWithProvisioningArtifact` — the one call
/// that makes that binding, and the whole deployment of this resource.
///
/// The identity is the TRIPLE it binds, which the naming rules already composed for the
/// resource, so nothing here replaces it.
pub(super) async fn associate_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ASSOCIATION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, ASSOCIATION_MEMBERS, &mut request);
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    call_service_catalog(ctx, region, ASSOCIATE_SERVICE_ACTION, &Value::Object(request)).await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Take that binding away again, by the triple the declaration states — which is this
/// resource's identity. One Service Catalog no longer holds is already in the state the
/// delete asks for.
pub(super) async fn disassociate_service_catalog_service_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, ASSOCIATION_MEMBERS, &mut request);
    match call_service_catalog(
        ctx,
        region,
        DISASSOCIATE_SERVICE_ACTION,
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal)
            if refusal.code == super::service_catalog::SERVICE_CATALOG_RESOURCE_NOT_FOUND =>
        {
            Ok(())
        }
        Err(refusal) => Err(refusal),
    }
}

/// The binding as Service Catalog reports it, for drift detection: that service publishes no
/// read of ONE association, so the binding is read out of the actions it reports for the
/// product version the declaration names
/// (`ListServiceActionsForProvisioningArtifact`). A version it no longer holds is a version
/// no action is bound to, which is the same answer.
pub(super) async fn describe_service_catalog_service_action_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, ASSOCIATION_MEMBERS, &mut request);
    let action_id = request
        .remove(SERVICE_ACTION_ID_MEMBER)
        .as_ref()
        .and_then(scalar_text)
        .unwrap_or_default();
    let answered = match call_service_catalog(
        ctx,
        region,
        LIST_SERVICE_ACTIONS_FOR_PROVISIONING_ARTIFACT,
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal)
            if refusal.code == super::service_catalog::SERVICE_CATALOG_RESOURCE_NOT_FOUND =>
        {
            return Ok(None)
        }
        Err(refusal) => return Err(refusal),
    };
    let bound = match answered.get(SERVICE_ACTION_SUMMARIES_MEMBER) {
        Some(Value::Array(summaries)) => summaries
            .iter()
            .any(|summary| reported_text(summary, ID_MEMBER).as_deref() == Some(&*action_id)),
        _ => false,
    };
    if !bound {
        return Ok(None);
    }
    let mut reported = Map::new();
    for property in SERVICE_ACTION_ASSOCIATION_IDENTITY {
        if let Some(value) = properties.get(*property) {
            reported.insert((*property).to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(reported)))
}

/// The `act-…` id one answer about an action carries, out of the summary its record holds.
fn reported_action_id(answered: &Value) -> Option<String> {
    answered
        .get(SERVICE_ACTION_DETAIL_MEMBER)
        .and_then(|detail| detail.get(SERVICE_ACTION_SUMMARY_MEMBER))
        .and_then(|summary| reported_text(summary, ID_MEMBER))
}

/// One declared `Definition` as the `ServiceActionDefinitionMap` that member takes: the
/// `{Key, Value}` pairs the type publishes, read as the map keyed by each pair's `Key`.
///
/// A pair with no key is no entry and contributes nothing; a value is carried as the text it
/// states, the map being `map<ServiceActionDefinitionKey, ServiceActionDefinitionValue>`. A
/// declaration that already states the MAP is passed through, so a template written either way
/// reaches that member as one document.
fn definition_map(declared: Option<&Value>) -> Value {
    match declared {
        Some(Value::Array(pairs)) => Value::Object(
            pairs
                .iter()
                .filter_map(|pair| {
                    let key = pair.get("Key").and_then(Value::as_str)?;
                    if key.is_empty() {
                        return None;
                    }
                    Some((
                        key.to_string(),
                        Value::String(
                            pair.get("Value").map(attribute_text).unwrap_or_default(),
                        ),
                    ))
                })
                .collect(),
        ),
        Some(Value::Object(members)) => Value::Object(members.clone()),
        _ => Value::Object(Map::new()),
    }
}

/// The inverse of [`definition_map`] for the drift read: the definition Service Catalog
/// reports as a MAP, back as the `{Key, Value}` list the type states it in — in key order, so
/// every read reports the same document.
fn definition_list(reported: &Value) -> Value {
    let Some(members) = reported.as_object() else {
        return Value::Array(Vec::new());
    };
    Value::Array(
        members
            .iter()
            .map(|(key, value)| {
                let mut pair = Map::new();
                pair.insert("Key".to_string(), Value::String(key.clone()));
                pair.insert("Value".to_string(), Value::String(attribute_text(value)));
                Value::Object(pair)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both types are types a template may DECLARE and types something PROVISIONS: a
    /// registered type the catalogue of recognised types does not carry would be refused at
    /// submit with "Unrecognized resource types", and a recognised type with no provisioner
    /// would deploy as declared-only — an action id that resolves to nothing in the service
    /// that is supposed to hold it.
    #[test]
    fn both_types_are_recognized_and_provisioned() {
        for resource_type in [
            SERVICECATALOG_SERVICE_ACTION,
            SERVICECATALOG_SERVICE_ACTION_ASSOCIATION,
        ] {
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

    /// A declared definition reaches that member as the MAP it is modelled as, whichever of
    /// the two spellings a template writes, and comes back as the list the type states.
    #[test]
    fn definition_round_trips_through_the_modelled_map() {
        let expected = serde_json::json!({ "Name": "AWS-RestartEC2Instance", "Version": "1" });
        let cases: &[(&str, Value)] = &[
            (
                "the list of pairs the type publishes",
                serde_json::json!([
                    { "Key": "Name", "Value": "AWS-RestartEC2Instance" },
                    { "Key": "Version", "Value": "1" },
                ]),
            ),
            ("the map itself", expected.clone()),
            (
                "a pair with no key",
                serde_json::json!([
                    { "Key": "Name", "Value": "AWS-RestartEC2Instance" },
                    { "Key": "", "Value": "dropped" },
                    { "Key": "Version", "Value": "1" },
                ]),
            ),
        ];
        for (case, declared) in cases {
            let mapped = definition_map(Some(declared));
            assert_eq!(
                mapped, expected,
                "case {case:?}: expected {expected}, got {mapped}"
            );
            let listed = definition_list(&mapped);
            assert_eq!(
                definition_map(Some(&listed)),
                expected,
                "case {case:?}: expected the reported list to read back as {expected}, it did \
                 not"
            );
        }
    }
}
