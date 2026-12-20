// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the six Amazon Cognito user-pool types a template
//! declares ON a pool that exists rather than as a pool of its own: the pool's log delivery
//! configuration, the threat-protection (risk) configuration and the classic hosted-UI
//! customization of one of its app clients, the membership of one of its users in one of its
//! groups, and the managed-login BRANDING style and TERMS documents of an app client.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`, with each type's
//! own NAME beside the arms that provision it so the registry of recognised types, the
//! return-value catalogue and the naming rules cannot spell them differently.
//!
//! ## What these six types are, and what identifies one
//!
//! None of the four CONFIGURATION types is a resource Amazon Cognito mints an identifier for.
//! Each is a record that service keeps ABOUT resources that already exist, written by one call
//! that REPLACES whatever that level held and read back by one call addressed by the same
//! values:
//!
//! * `AWS::Cognito::LogDeliveryConfiguration` is `SetLogDeliveryConfiguration` in template
//!   form. A pool has at most one logging configuration — the call takes the `UserPoolId` and
//!   nothing else to address it, and `GetLogDeliveryConfiguration` reports it the same way — so
//!   what identifies the resource is the POOL it is on, which is the single part of its primary
//!   identifier ([`LOG_DELIVERY_CONFIGURATION_IDENTITY`]) and what its `Ref` returns.
//! * `AWS::Cognito::UserPoolRiskConfigurationAttachment` is `SetRiskConfiguration`, addressed
//!   by the pool and the app client the settings are stored against, so the PAIR is its
//!   identity ([`RISK_CONFIGURATION_ATTACHMENT_IDENTITY`]).
//! * `AWS::Cognito::UserPoolUICustomizationAttachment` is `SetUICustomization`, addressed the
//!   same way.
//!
//! For both of those, a declaration asks for the POOL-LEVEL record — the one every app client
//! with no settings of its own inherits — by naming `ALL`, which is the `ClientId` the owning
//! API itself reads as that level, so the value travels as the declaration wrote it and the
//! identity carries it.
//! * `AWS::Cognito::UserPoolUserToGroupAttachment` is `AdminAddUserToGroup`: the membership of
//!   one user in one group of one pool, which that call makes and
//!   `AdminRemoveUserFromGroup` takes away. Amazon Cognito mints no identifier for a
//!   membership — every call on one names the three together — so the TRIPLE is its identity
//!   ([`USER_TO_GROUP_ATTACHMENT_IDENTITY`]).
//!
//! The two MANAGED LOGIN types are the other case: each is a resource of its own whose
//! identifier that service mints.
//! `CreateManagedLoginBranding` answers the `ManagedLoginBrandingId` it assigned and
//! `CreateTerms` the `TermsId` it assigned — each a `uuid` no naming rule could compute — and
//! every later call on one takes that id beside the pool that holds it, so the identity in
//! force is the pool and the minted id joined
//! ([`MANAGED_LOGIN_BRANDING_IDENTITY`], [`TERMS_IDENTITY`]) and the id itself is the one
//! attribute each type publishes.
//!
//! ## The properties
//!
//! Each type's properties ARE the members of the call that writes it, under the same names, so
//! a declared value travels into the request as written. A declared property no call here
//! applies is REFUSED rather than dropped ([`refuse_unapplied_properties`]): a resource
//! reported created with less than its declaration asked for is the shallow success these arms
//! exist to avoid.

use super::*;

/// The resource types this module provisions. The middle segment is the cognito-idp model's
/// own `awsService.cloudFormationName` (`Cognito`).
pub(in crate::state) const COGNITO_LOG_DELIVERY_CONFIGURATION: &str =
    "AWS::Cognito::LogDeliveryConfiguration";
/// See [`COGNITO_LOG_DELIVERY_CONFIGURATION`].
pub(in crate::state) const COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT: &str =
    "AWS::Cognito::UserPoolRiskConfigurationAttachment";
/// See [`COGNITO_LOG_DELIVERY_CONFIGURATION`].
pub(in crate::state) const COGNITO_USER_POOL_UI_CUSTOMIZATION_ATTACHMENT: &str =
    "AWS::Cognito::UserPoolUICustomizationAttachment";
/// See [`COGNITO_LOG_DELIVERY_CONFIGURATION`].
pub(in crate::state) const COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT: &str =
    "AWS::Cognito::UserPoolUserToGroupAttachment";
/// See [`COGNITO_LOG_DELIVERY_CONFIGURATION`].
pub(in crate::state) const COGNITO_MANAGED_LOGIN_BRANDING: &str =
    "AWS::Cognito::ManagedLoginBranding";
/// See [`COGNITO_LOG_DELIVERY_CONFIGURATION`].
pub(in crate::state) const COGNITO_TERMS: &str = "AWS::Cognito::Terms";

/// The parts of each type's primary identifier, in the order they are joined in — read by
/// [`crate::state::template::composite_identity_properties`], so what a `Ref` resolves to and
/// what these arms address the record by cannot disagree.
pub(in crate::state) const LOG_DELIVERY_CONFIGURATION_IDENTITY: &[&str] = &[USER_POOL_ID];
/// See [`LOG_DELIVERY_CONFIGURATION_IDENTITY`].
pub(in crate::state) const RISK_CONFIGURATION_ATTACHMENT_IDENTITY: &[&str] =
    &[USER_POOL_ID, CLIENT_ID];
/// See [`LOG_DELIVERY_CONFIGURATION_IDENTITY`].
pub(in crate::state) const UI_CUSTOMIZATION_ATTACHMENT_IDENTITY: &[&str] =
    &[USER_POOL_ID, CLIENT_ID];
/// See [`LOG_DELIVERY_CONFIGURATION_IDENTITY`].
pub(in crate::state) const USER_TO_GROUP_ATTACHMENT_IDENTITY: &[&str] =
    &[USER_POOL_ID, GROUP_NAME, USERNAME];
/// See [`LOG_DELIVERY_CONFIGURATION_IDENTITY`]. The second part is the id
/// `CreateManagedLoginBranding` MINTED, which no declaration carries: the identity is built
/// from that answer instead ([`create_managed_login_branding`]).
pub(in crate::state) const MANAGED_LOGIN_BRANDING_IDENTITY: &[&str] =
    &[USER_POOL_ID, MANAGED_LOGIN_BRANDING_ID];
/// See [`MANAGED_LOGIN_BRANDING_IDENTITY`]; the minted part here is `CreateTerms`'s own
/// `TermsId`.
pub(in crate::state) const TERMS_IDENTITY: &[&str] = &[USER_POOL_ID, TERMS_ID];

/// The member every call here addresses a pool by, and the property each of these types names
/// its pool in.
const USER_POOL_ID: &str = "UserPoolId";

/// The member the client-scoped calls address an app client by, and the property the two
/// attachment types and the two managed-login types name their app client in. A declaration
/// that names the POOL-LEVEL record states the `ClientId` the owning API reads as that level,
/// so the value travels as written.
const CLIENT_ID: &str = "ClientId";

/// The two members `AdminAddUserToGroup` names a membership by beside the pool, spelled
/// identically on both sides.
const GROUP_NAME: &str = "GroupName";
const USERNAME: &str = "Username";

/// The id `CreateManagedLoginBranding` mints for a style, which is the second part of the
/// resource's identity and the one attribute `AWS::Cognito::ManagedLoginBranding` publishes.
const MANAGED_LOGIN_BRANDING_ID: &str = "ManagedLoginBrandingId";

/// The member `CreateManagedLoginBranding` answers the created style under.
const MANAGED_LOGIN_BRANDING: &str = "ManagedLoginBranding";

/// The id `CreateTerms` mints for a set of terms documents, which is the second part of the
/// resource's identity and the one attribute `AWS::Cognito::Terms` publishes.
const TERMS_ID: &str = "TermsId";

/// The member `CreateTerms` answers the created documents under.
const TERMS: &str = "Terms";

/// The attribute names the two managed-login types publish, read by
/// [`crate::state::template::published_attribute_names`] so the catalogue and the arms that
/// report each value cannot name it differently.
pub(in crate::state) const MANAGED_LOGIN_BRANDING_ATTRIBUTES: &[&str] =
    &[MANAGED_LOGIN_BRANDING_ID];
/// See [`MANAGED_LOGIN_BRANDING_ATTRIBUTES`].
pub(in crate::state) const TERMS_ATTRIBUTES: &[&str] = &[TERMS_ID];

/// The error code Amazon Cognito answers for a pool, app client, group or style it does not
/// hold, which is what says a delete has nothing left to remove.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The second code that service answers for a USER it does not hold, which says the same about
/// a membership's user as [`NOT_FOUND`] says about the pool it would be in.
const USER_NOT_FOUND: &str = "UserNotFoundException";

/// The properties of `AWS::Cognito::LogDeliveryConfiguration`, both of them members of
/// `SetLogDeliveryConfiguration` under the same name
/// (`smithy_query(query="operation",operation="SetLogDeliveryConfiguration")`).
const LOG_DELIVERY_PROPERTIES: &[&str] = &["LogConfigurations", USER_POOL_ID];

/// The member carrying the pool's logging destinations, which the call REQUIRES: a declaration
/// that states none asks for a pool with no logging destination at all, which is the empty list
/// that member's own `@length(min: 0)` admits.
const LOG_CONFIGURATIONS: &str = "LogConfigurations";

/// The properties of `AWS::Cognito::UserPoolRiskConfigurationAttachment`, every one of them a
/// member of `SetRiskConfiguration` under the same name
/// (`smithy_query(query="operation",operation="SetRiskConfiguration")`).
const RISK_PROPERTIES: &[&str] = &[
    "AccountTakeoverRiskConfiguration",
    CLIENT_ID,
    "CompromisedCredentialsRiskConfiguration",
    "RiskExceptionConfiguration",
    USER_POOL_ID,
];

/// Those of [`RISK_PROPERTIES`] that are the settings themselves rather than the level they are
/// stored at.
const RISK_SETTINGS: &[&str] = &[
    "AccountTakeoverRiskConfiguration",
    "CompromisedCredentialsRiskConfiguration",
    "RiskExceptionConfiguration",
];

/// The properties of `AWS::Cognito::UserPoolUICustomizationAttachment`, every one of them a
/// member of `SetUICustomization` under the same name
/// (`smithy_query(query="operation",operation="SetUICustomization")`); the type publishes no
/// property for that call's `ImageFile`.
const UI_CUSTOMIZATION_PROPERTIES: &[&str] = &[CSS, CLIENT_ID, USER_POOL_ID];

/// The one setting a UI customization declaration carries: the stylesheet the hosted pages are
/// served with.
const CSS: &str = "CSS";

/// The properties of `AWS::Cognito::UserPoolUserToGroupAttachment`, every one of them a member
/// of `AdminAddUserToGroup` under the same name.
const USER_TO_GROUP_PROPERTIES: &[&str] = &[GROUP_NAME, USER_POOL_ID, USERNAME];

/// The properties of `AWS::Cognito::ManagedLoginBranding`. All but the last are members of
/// `CreateManagedLoginBranding` under the same name
/// (`smithy_query(query="operation",operation="CreateManagedLoginBranding")`);
/// `ReturnMergedResources` is a member of the READ that type publishes as a property of its
/// own, so it names no value a create or an update carries.
const MANAGED_LOGIN_BRANDING_PROPERTIES: &[&str] = &[
    "Assets",
    CLIENT_ID,
    "ReturnMergedResources",
    "Settings",
    USE_COGNITO_PROVIDED_VALUES,
    USER_POOL_ID,
];

/// Those of [`MANAGED_LOGIN_BRANDING_PROPERTIES`] that are the STYLE itself — the members both
/// `CreateManagedLoginBranding` and `UpdateManagedLoginBranding` take beside the resource they
/// address.
const MANAGED_LOGIN_BRANDING_STYLE: &[&str] = &["Assets", "Settings", USE_COGNITO_PROVIDED_VALUES];

/// The member of both those calls that asks for Amazon Cognito's own default style, which that
/// API models as a BOOLEAN — a template may write one as a quoted scalar or feed it through a
/// `Ref` to a `String` parameter, so it is read through [`declared_flag`].
const USE_COGNITO_PROVIDED_VALUES: &str = "UseCognitoProvidedValues";

/// The member of the READ that asks for the style merged with the defaults, modelled as a
/// boolean in the same position.
const RETURN_MERGED_RESOURCES: &str = "ReturnMergedResources";

/// The properties of `AWS::Cognito::Terms`, every one of them a member of `CreateTerms` under
/// the same name (`smithy_query(query="operation",operation="CreateTerms")`).
const TERMS_PROPERTIES: &[&str] = &[
    CLIENT_ID,
    "Enforcement",
    "Links",
    "TermsName",
    "TermsSource",
    USER_POOL_ID,
];

/// Those of [`TERMS_PROPERTIES`] that `UpdateTerms` also takes: everything but the app client
/// the documents are assigned to, which is fixed when they are created.
const TERMS_UPDATE_MEMBERS: &[&str] = &["Enforcement", "Links", "TermsName", "TermsSource"];

/// Create the log delivery configuration an `AWS::Cognito::LogDeliveryConfiguration` declares,
/// so a client that deployed the stack reads the destinations back with
/// `GetLogDeliveryConfiguration` on the pool this resource's `Ref` names.
pub(super) async fn create_log_delivery_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, LOG_DELIVERY_PROPERTIES)?;
    let request = log_delivery_request(resource, &resource.properties)?;
    call_cognito_idp(ctx, region, "SetLogDeliveryConfiguration", &request).await?;
    Ok(binding_created(resource))
}

/// Apply a CHANGED log-delivery declaration: the same call again, which REPLACES the whole
/// configuration the pool holds, so a destination the new declaration leaves out is left out of
/// the request too rather than carried over.
pub(super) async fn update_log_delivery_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, LOG_DELIVERY_PROPERTIES)?;
    let request = log_delivery_request(resource, declared)?;
    call_cognito_idp(ctx, region, "SetLogDeliveryConfiguration", &request).await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Delete the configuration a stack created: the same call with NO destination at all, which is
/// the state a pool no stack ever configured is in — Amazon Cognito publishes no call that
/// removes a pool's logging configuration, and "`LogConfigurations`" is the whole configuration
/// in force.
pub(super) async fn delete_log_delivery_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        LOG_CONFIGURATIONS: Vec::<Value>::new(),
    });
    absent_is_removed(call_cognito_idp(ctx, region, "SetLogDeliveryConfiguration", &request).await)
}

/// The configuration as Amazon Cognito reports it, for drift detection: the answer of
/// `GetLogDeliveryConfiguration`, whose `LogDeliveryConfigurationType` carries the very members
/// the type declares its properties with. A pool that service no longer holds was deleted.
pub(super) async fn describe_log_delivery_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({USER_POOL_ID: binding_pool(resource)?});
    match call_cognito_idp(ctx, region, "GetLogDeliveryConfiguration", &request).await {
        Ok(answer) => Ok(answer.get("LogDeliveryConfiguration").map(|reported| {
            reported_as_properties(
                reported,
                &[
                    (USER_POOL_ID, USER_POOL_ID),
                    (LOG_CONFIGURATIONS, LOG_CONFIGURATIONS),
                ],
            )
        })),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `SetLogDeliveryConfiguration` request one declaration states: the pool it is on, and the
/// destinations it asks for — the empty list where it states none, that member being required
/// and the call replacing the whole configuration.
fn log_delivery_request(resource: &StoredResource, properties: &Value) -> Result<Value, Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    request.insert(
        LOG_CONFIGURATIONS.to_string(),
        properties
            .get(LOG_CONFIGURATIONS)
            .filter(|declared| !declared.is_null())
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    Ok(Value::Object(request))
}

/// Set the threat-protection configuration an `AWS::Cognito::UserPoolRiskConfigurationAttachment`
/// declares, so `DescribeRiskConfiguration` of the level this resource's `Ref` names reports
/// what the stack asked for.
pub(super) async fn create_risk_configuration_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, RISK_PROPERTIES)?;
    let request = risk_request(resource, &resource.properties)?;
    call_cognito_idp(ctx, region, "SetRiskConfiguration", &request).await?;
    Ok(binding_created(resource))
}

/// Apply a CHANGED risk declaration: the same call again, which REPLACES the settings the level
/// holds, so a setting the new declaration leaves out is left out of the request too.
pub(super) async fn update_risk_configuration_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, RISK_PROPERTIES)?;
    let request = risk_request(resource, declared)?;
    call_cognito_idp(ctx, region, "SetRiskConfiguration", &request).await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Delete the settings a stack put on one level: the same call with none of the three settings,
/// which is "to set the risk configuration for the user pool to defaults, send this request with
/// only the `UserPoolId` parameter" and "to reset the threat protection settings of an app client
/// to be inherited from the user pool, send `UserPoolId` and `ClientId` parameters only" — the
/// state a level no stack ever configured is in, that service publishing no call that removes
/// one.
pub(super) async fn delete_risk_configuration_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    absent_is_removed(
        call_cognito_idp(ctx, region, "SetRiskConfiguration", &Value::Object(request)).await,
    )
}

/// The settings as Amazon Cognito reports them, for drift detection: the answer of
/// `DescribeRiskConfiguration`, whose `RiskConfigurationType` carries the very members the type
/// declares its properties with.
pub(super) async fn describe_risk_configuration_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    match call_cognito_idp(
        ctx,
        region,
        "DescribeRiskConfiguration",
        &Value::Object(request),
    )
    .await
    {
        Ok(answer) => Ok(answer.get("RiskConfiguration").map(|reported| {
            let mut pairs: Vec<(&str, &str)> = vec![(USER_POOL_ID, USER_POOL_ID)];
            pairs.extend(RISK_SETTINGS.iter().map(|member| (*member, *member)));
            reported_as_properties(reported, &pairs)
        })),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `SetRiskConfiguration` request one declaration states: the level it configures, and the
/// settings it asks for. The `ClientId` travels as written, the POOL-LEVEL record being the one
/// the owning API's own `ALL` names.
fn risk_request(resource: &StoredResource, properties: &Value) -> Result<Value, Refusal> {
    let mut request = declared_members(properties, RISK_SETTINGS, &[]);
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    Ok(Value::Object(request))
}

/// Set the classic hosted-UI branding an `AWS::Cognito::UserPoolUICustomizationAttachment`
/// declares, so `GetUICustomization` of the level this resource's `Ref` names serves the
/// stylesheet the stack asked for.
pub(super) async fn create_ui_customization_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        &resource.properties,
        &resource.resource_type,
        UI_CUSTOMIZATION_PROPERTIES,
    )?;
    let request = ui_customization_request(resource, &resource.properties)?;
    call_cognito_idp(ctx, region, "SetUICustomization", &request).await?;
    Ok(binding_created(resource))
}

/// Apply a CHANGED customization declaration: the same call again, which replaces the branding
/// the level holds.
pub(super) async fn update_ui_customization_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(
        declared,
        &resource.resource_type,
        UI_CUSTOMIZATION_PROPERTIES,
    )?;
    let request = ui_customization_request(resource, declared)?;
    call_cognito_idp(ctx, region, "SetUICustomization", &request).await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Delete the branding a stack put on one level: the same call with an EMPTY stylesheet, which
/// is how that API clears one ("to clear the UI customization for a user pool or app client,
/// send a request with blank or empty parameters"), Amazon Cognito publishing no call that
/// removes a customization.
pub(super) async fn delete_ui_customization_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    request.insert(CSS.to_string(), Value::String(String::new()));
    absent_is_removed(
        call_cognito_idp(ctx, region, "SetUICustomization", &Value::Object(request)).await,
    )
}

/// The branding as Amazon Cognito reports it, for drift detection: the answer of
/// `GetUICustomization`, whose `UICustomizationType` carries the `CSS` and the `ClientId` of the
/// level it reports.
pub(super) async fn describe_ui_customization_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    match call_cognito_idp(ctx, region, "GetUICustomization", &Value::Object(request)).await {
        Ok(answer) => Ok(answer.get("UICustomization").map(|reported| {
            reported_as_properties(
                reported,
                &[
                    (USER_POOL_ID, USER_POOL_ID),
                    (CLIENT_ID, CLIENT_ID),
                    (CSS, CSS),
                ],
            )
        })),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `SetUICustomization` request one declaration states. The `ClientId` travels as written —
/// `ALL` is a value this call itself reads as the pool-level record — and the stylesheet is sent
/// whether or not the declaration states one, the call replacing the branding in force.
fn ui_customization_request(
    resource: &StoredResource,
    properties: &Value,
) -> Result<Value, Refusal> {
    let mut request = Map::new();
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    if let Some(client) = property(resource, CLIENT_ID) {
        request.insert(CLIENT_ID.to_string(), Value::String(client));
    }
    request.insert(
        CSS.to_string(),
        properties
            .get(CSS)
            .filter(|declared| !declared.is_null())
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );
    Ok(Value::Object(request))
}

/// Put the user an `AWS::Cognito::UserPoolUserToGroupAttachment` declares in the group it names,
/// so `AdminListGroupsForUser` reports that group for that user.
///
/// `Err` is Amazon Cognito's own refusal of the membership — a `Username` the pool holds no user
/// under, a `GroupName` it holds no group under — which is what FAILS this resource rather than
/// the group or the user the template also declares.
pub(super) async fn create_user_to_group_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        &resource.properties,
        &resource.resource_type,
        USER_TO_GROUP_PROPERTIES,
    )?;
    let request = membership_document(resource)?;
    call_cognito_idp(ctx, region, "AdminAddUserToGroup", &request).await?;
    Ok(binding_created(resource))
}

/// Take the membership a stack created away, through the one call that undoes it. A pool, a
/// group or a user Amazon Cognito no longer holds cannot hold the membership either, and both
/// of its codes for that are judged on the CODE and never on a message.
pub(super) async fn delete_user_to_group_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = membership_document(resource)?;
    absent_is_removed(call_cognito_idp(ctx, region, "AdminRemoveUserFromGroup", &request).await)
}

/// Whether the membership is still in force, for drift detection: the groups
/// `AdminListGroupsForUser` reports for the user, which is the only read Amazon Cognito
/// publishes about one. A membership that is gone — and a user or a pool that service no longer
/// holds — reports nothing, which is the resource being deleted.
pub(super) async fn describe_user_to_group_attachment(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        USERNAME: declared_text(resource, USERNAME)?,
    });
    let group = declared_text(resource, GROUP_NAME)?;
    match call_cognito_idp(ctx, region, "AdminListGroupsForUser", &request).await {
        Ok(answer) => {
            let joined = answer
                .get("Groups")
                .and_then(Value::as_array)
                .is_some_and(|groups| {
                    groups.iter().any(|reported| {
                        reported.get(GROUP_NAME).and_then(Value::as_str) == Some(group.as_str())
                    })
                });
            if joined {
                Ok(Some(membership_document(resource)?))
            } else {
                Ok(None)
            }
        }
        Err(refusal) if refusal.code == NOT_FOUND || refusal.code == USER_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The three members every call on a membership names it by, as one declaration states them —
/// which is also the document the drift comparison reads, the type's property names and the
/// call's member names being the same three.
fn membership_document(resource: &StoredResource) -> Result<Value, Refusal> {
    Ok(serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        GROUP_NAME: declared_text(resource, GROUP_NAME)?,
        USERNAME: declared_text(resource, USERNAME)?,
    }))
}

/// Create the managed-login branding style an `AWS::Cognito::ManagedLoginBranding` declares, and
/// report the id Amazon Cognito minted as the second part of the resource's identity.
pub(super) async fn create_managed_login_branding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        &resource.properties,
        &resource.resource_type,
        MANAGED_LOGIN_BRANDING_PROPERTIES,
    )?;
    let mut request = declared_members(
        &resource.properties,
        MANAGED_LOGIN_BRANDING_STYLE,
        &[USE_COGNITO_PROVIDED_VALUES],
    );
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    request.insert(
        CLIENT_ID.to_string(),
        Value::String(declared_text(resource, CLIENT_ID)?),
    );
    let answered = call_cognito_idp(
        ctx,
        region,
        "CreateManagedLoginBranding",
        &Value::Object(request),
    )
    .await?;
    let branding_id = minted_id(
        &answered,
        MANAGED_LOGIN_BRANDING,
        MANAGED_LOGIN_BRANDING_ID,
        resource,
    )?;
    minted_identity(resource, MANAGED_LOGIN_BRANDING_ID, branding_id)
}

/// Apply a CHANGED branding declaration through `UpdateManagedLoginBranding`, which takes the
/// style's own id so the resource keeps its identity. The app client it is assigned to is fixed
/// when the style is made — that call carries no `ClientId` — so a declaration restating it asks
/// for a different style and is replaced rather than reaching here
/// ([`crate::state::template::replacement_properties`]).
pub(super) async fn update_managed_login_branding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(
        declared,
        &resource.resource_type,
        MANAGED_LOGIN_BRANDING_PROPERTIES,
    )?;
    let mut request = declared_members(
        declared,
        MANAGED_LOGIN_BRANDING_STYLE,
        &[USE_COGNITO_PROVIDED_VALUES],
    );
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    request.insert(
        MANAGED_LOGIN_BRANDING_ID.to_string(),
        Value::String(recorded_id(resource, MANAGED_LOGIN_BRANDING_ID)?),
    );
    call_cognito_idp(
        ctx,
        region,
        "UpdateManagedLoginBranding",
        &Value::Object(request),
    )
    .await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Delete the style a stack created, addressed by the pool and the id Amazon Cognito minted.
pub(super) async fn delete_managed_login_branding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        MANAGED_LOGIN_BRANDING_ID: recorded_id(resource, MANAGED_LOGIN_BRANDING_ID)?,
    });
    absent_is_removed(
        call_cognito_idp(ctx, region, "DeleteManagedLoginBranding", &request).await,
    )
}

/// The style as Amazon Cognito reports it, for drift detection: the answer of
/// `DescribeManagedLoginBranding`, whose `ManagedLoginBrandingType` carries the members the type
/// declares its style properties with.
pub(super) async fn describe_managed_login_branding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        MANAGED_LOGIN_BRANDING_ID: recorded_id(resource, MANAGED_LOGIN_BRANDING_ID)?,
        RETURN_MERGED_RESOURCES: merged_resources_asked_for(&resource.properties),
    });
    match call_cognito_idp(ctx, region, "DescribeManagedLoginBranding", &request).await {
        Ok(answer) => Ok(answer.get(MANAGED_LOGIN_BRANDING).map(|reported| {
            reported_as_properties(
                reported,
                &[
                    (USER_POOL_ID, USER_POOL_ID),
                    ("Settings", "Settings"),
                    ("Assets", "Assets"),
                    (USE_COGNITO_PROVIDED_VALUES, USE_COGNITO_PROVIDED_VALUES),
                ],
            )
        })),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Create the terms documents an `AWS::Cognito::Terms` declares, and report the `TermsId` Amazon
/// Cognito minted as the second part of the resource's identity.
pub(super) async fn create_terms(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, TERMS_PROPERTIES)?;
    let mut request = declared_members(&resource.properties, TERMS_UPDATE_MEMBERS, &[]);
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    request.insert(
        CLIENT_ID.to_string(),
        Value::String(declared_text(resource, CLIENT_ID)?),
    );
    let answered = call_cognito_idp(ctx, region, "CreateTerms", &Value::Object(request)).await?;
    let terms_id = minted_id(&answered, TERMS, TERMS_ID, resource)?;
    minted_identity(resource, TERMS_ID, terms_id)
}

/// Apply a CHANGED terms declaration through `UpdateTerms`, which takes the documents' own id so
/// the resource keeps its identity.
pub(super) async fn update_terms(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, TERMS_PROPERTIES)?;
    let mut request = declared_members(declared, TERMS_UPDATE_MEMBERS, &[]);
    request.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    request.insert(
        TERMS_ID.to_string(),
        Value::String(recorded_id(resource, TERMS_ID)?),
    );
    call_cognito_idp(ctx, region, "UpdateTerms", &Value::Object(request)).await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Delete the documents a stack created, addressed by the pool and the id Amazon Cognito minted.
pub(super) async fn delete_terms(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        TERMS_ID: recorded_id(resource, TERMS_ID)?,
    });
    absent_is_removed(call_cognito_idp(ctx, region, "DeleteTerms", &request).await)
}

/// The documents as Amazon Cognito reports them, for drift detection: the answer of
/// `DescribeTerms`, whose `TermsType` carries the members the type declares its properties with.
pub(super) async fn describe_terms(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        USER_POOL_ID: binding_pool(resource)?,
        TERMS_ID: recorded_id(resource, TERMS_ID)?,
    });
    match call_cognito_idp(ctx, region, "DescribeTerms", &request).await {
        Ok(answer) => Ok(answer.get(TERMS).map(|reported| {
            let mut pairs: Vec<(&str, &str)> =
                vec![(USER_POOL_ID, USER_POOL_ID), (CLIENT_ID, CLIENT_ID)];
            pairs.extend(TERMS_UPDATE_MEMBERS.iter().map(|member| (*member, *member)));
            reported_as_properties(reported, &pairs)
        })),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// What a CONFIGURATION type's create reports: no attribute of its own, and the identity its
/// type's primary identifier makes of the resolved properties the call was built from — the one
/// function that computes a composite identity, so a `Ref` of one resolves to exactly the values
/// a client splits back into the arguments the owning service's own read takes.
fn binding_created(resource: &StoredResource) -> Created {
    Created {
        physical_resource_id: crate::state::template::composite_identity(
            &resource.resource_type,
            &resource.properties,
        ),
        attributes: BTreeMap::new(),
    }
}

/// What a MANAGED LOGIN type's create reports: the identity built from the pool and the id that
/// service minted, and that id as the one attribute the type publishes.
fn minted_identity(
    resource: &StoredResource,
    attribute: &str,
    minted: String,
) -> Result<Created, Refusal> {
    let mut properties = resource.properties.as_object().cloned().unwrap_or_default();
    properties.insert(USER_POOL_ID.to_string(), Value::String(binding_pool(resource)?));
    properties.insert(attribute.to_string(), Value::String(minted.clone()));
    Ok(Created {
        physical_resource_id: crate::state::template::composite_identity(
            &resource.resource_type,
            &Value::Object(properties),
        ),
        attributes: BTreeMap::from([(attribute.to_string(), minted)]),
    })
}

/// The identifier a create ANSWERED under `container.member`, or the refusal for an answer that
/// identifies nothing — without it a reference to the resource would resolve to no value a call
/// of the owning service takes.
fn minted_id(
    answered: &Value,
    container: &str,
    member: &str,
    resource: &StoredResource,
) -> Result<String, Refusal> {
    answered
        .get(container)
        .and_then(|reported| reported.get(member))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "Amazon Cognito reported no {member} for the {} it created, which is what a \
                 reference to this resource resolves to",
                resource.resource_type
            ),
        })
}

/// The minted half of a managed-login resource's identity, read off the record: the attribute
/// the create reported it under, and otherwise the last part of the identifier the resource is
/// published under.
fn recorded_id(resource: &StoredResource, attribute: &str) -> Result<String, Refusal> {
    if let Some(recorded) = resource.attributes.get(attribute).filter(|id| !id.is_empty()) {
        return Ok(recorded.clone());
    }
    resource
        .physical_resource_id
        .rsplit(crate::state::template::COMPOSITE_IDENTITY_SEPARATOR)
        .next()
        .filter(|id| !id.is_empty() && *id != resource.physical_resource_id)
        .map(ToString::to_string)
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!("{} carries no {attribute}", resource.resource_type),
        })
}

/// Whether a branding declaration asks for the style MERGED with Amazon Cognito's own defaults,
/// which is the one member the read takes beyond the resource it addresses — the type publishes
/// it as a property of its own and that API models it as a boolean, with `@default false`.
fn merged_resources_asked_for(properties: &Value) -> bool {
    properties
        .as_object()
        .and_then(|declared| declared_flag(declared, RETURN_MERGED_RESOURCES))
        .unwrap_or(false)
}

/// The pool a declaration of any of these types names — the first part of every one of their
/// identities, and the member every call here is addressed by.
fn binding_pool(resource: &StoredResource) -> Result<String, Refusal> {
    declared_text(resource, USER_POOL_ID)
}

/// The text one REQUIRED property states, or the refusal for a declaration that states none of
/// it: such a declaration describes nothing that could be created, so it is refused here rather
/// than sent as a request the owning service would have to reject.
fn declared_text(resource: &StoredResource, name: &str) -> Result<String, Refusal> {
    property(resource, name).ok_or_else(|| Refusal {
        code: MISSING_PROPERTY_CODE.to_string(),
        message: format!("{} declares no {name}", resource.resource_type),
    })
}

/// The members of `members` a declaration states, as the request carries them: each is spelled
/// identically on both sides, so the value travels as the template wrote it — except a member
/// the API models as a BOOLEAN, read through [`declared_flag`], which is this module's one
/// spelling rule for a property carrying a flag.
fn declared_members(properties: &Value, members: &[&str], flags: &[&str]) -> Map<String, Value> {
    let mut request = Map::new();
    let Some(declared) = properties.as_object() else {
        return request;
    };
    for member in members {
        let Some(value) = declared.get(*member).filter(|value| !value.is_null()) else {
            continue;
        };
        let carried = if flags.contains(member) {
            declared_flag(declared, member).map_or_else(|| value.clone(), Value::Bool)
        } else {
            value.clone()
        };
        request.insert((*member).to_string(), carried);
    }
    request
}

/// The refusal for a declared property no call here applies, naming which property it was:
/// refusing is what keeps a resource from being reported as created — or as updated — with less
/// than its declaration asked for. `properties` is the document the deployment DECLARES, which
/// on an update is not the one the record carries.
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
            code: crate::state::provisioning::HANDLER_ERROR_INVALID_REQUEST.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {resource_type}"
            ),
        });
    }
    Ok(())
}

/// A removal whose resource the owning service no longer holds is already in the state the
/// delete asks for, judged on the CODE and never on a message: both of Amazon Cognito's 404
/// codes say so ([`NOT_FOUND`], [`USER_NOT_FOUND`]).
fn absent_is_removed(answered: Result<Value, Refusal>) -> Result<(), Refusal> {
    match answered {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND || refusal.code == USER_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

#[cfg(test)]
mod tests;
