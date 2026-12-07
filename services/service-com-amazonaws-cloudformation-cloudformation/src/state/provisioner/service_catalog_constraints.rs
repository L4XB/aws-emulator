// SPDX-License-Identifier: CC0-1.0

//! AWS Service Catalog's CONSTRAINTS: the five rules a portfolio puts on one of its products,
//! which a template declares as `AWS::ServiceCatalog::LaunchRoleConstraint`,
//! `::LaunchNotificationConstraint`, `::LaunchTemplateConstraint`, `::ResourceUpdateConstraint`
//! and `::StackSetConstraint`. One file of [`super`]'s per-type arms, dispatched to by its
//! `Provisioner`, over the wire identity [`super::service_catalog`] owns.
//!
//! ## One call, five types
//!
//! All five are the SAME resource of Service Catalog's: `CreateConstraint` takes the portfolio
//! and product the rule is about, the constraint's `Type` — `LAUNCH`, `NOTIFICATION`,
//! `TEMPLATE`, `RESOURCE_UPDATE` or `STACKSET` — and its `Parameters`, "the constraint
//! parameters, in JSON format. The syntax depends on the constraint type"
//! (`smithy_query(query="doc",shape="CreateConstraintInput",member="Parameters")`). So the
//! type a template declares says which `Type` the call carries, and the properties that type
//! publishes beyond the pair are what its own `Parameters` document is built out of
//! ([`Kind::parameters`]). Everything else — the create, the update, the delete, the read — is
//! one set of arms.
//!
//! ## Why the resource is really created
//!
//! `CreateConstraint` takes no identifier and answers the `ConstraintDetail` Service Catalog
//! MINTED, whose `ConstraintId` is the `cons-…` handle `DescribeConstraint`,
//! `UpdateConstraint`, `DeleteConstraint` and `ListConstraintsForPortfolio` address the
//! constraint by — so that id is the resource's physical id, replacing the stand-in the naming
//! rules computed, and [`super::super::template::identity_is_service_assigned`] names all five
//! types.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value: every constraint rule is Service Catalog's own — the
//! portfolio and the product must exist, one product in one portfolio carries at most one
//! constraint of a given type, and a stack-set constraint's account list must name AWS
//! accounts — so a declaration outside one of them is refused BY that service, and that
//! refusal is what fails the resource and rolls the stack back. A
//! `Template format error: Unrecognized resource types` is never the answer for one of these
//! types, which is what registering them in [`super::super::resource_types`] settles.

use super::service_catalog::{
    call_service_catalog, declared_properties, idempotency_token, minted_nothing, read_by_id,
    refuse_unmapped_declaration, ID_MEMBER, IDEMPOTENCY_TOKEN_MEMBER, PORTFOLIO_ID_MEMBER,
    PRODUCT_ID_MEMBER,
};
use super::*;

/// The five constraint resource types, as a template declares them.
pub(in crate::state) const SERVICECATALOG_LAUNCH_ROLE_CONSTRAINT: &str =
    "AWS::ServiceCatalog::LaunchRoleConstraint";
pub(in crate::state) const SERVICECATALOG_LAUNCH_NOTIFICATION_CONSTRAINT: &str =
    "AWS::ServiceCatalog::LaunchNotificationConstraint";
pub(in crate::state) const SERVICECATALOG_LAUNCH_TEMPLATE_CONSTRAINT: &str =
    "AWS::ServiceCatalog::LaunchTemplateConstraint";
pub(in crate::state) const SERVICECATALOG_RESOURCE_UPDATE_CONSTRAINT: &str =
    "AWS::ServiceCatalog::ResourceUpdateConstraint";
pub(in crate::state) const SERVICECATALOG_STACK_SET_CONSTRAINT: &str =
    "AWS::ServiceCatalog::StackSetConstraint";

/// The operations this file calls, as that service's own model names them.
const CREATE_CONSTRAINT: &str = "CreateConstraint";
const UPDATE_CONSTRAINT: &str = "UpdateConstraint";
const DELETE_CONSTRAINT: &str = "DeleteConstraint";
const DESCRIBE_CONSTRAINT: &str = "DescribeConstraint";

/// The members the create takes the constraint's kind and its parameters in, and the members a
/// read answers the constraint's record and that document in.
const TYPE_MEMBER: &str = "Type";
const PARAMETERS_MEMBER: &str = "Parameters";
const CONSTRAINT_DETAIL_MEMBER: &str = "ConstraintDetail";
const CONSTRAINT_PARAMETERS_MEMBER: &str = "ConstraintParameters";
const CONSTRAINT_ID_MEMBER: &str = "ConstraintId";
const DESCRIPTION_MEMBER: &str = "Description";

/// The `Version` a `RESOURCE_UPDATE` constraint's parameters carry, from that member's own
/// documentation: `{"Version":"2.0","Properties":{"TagUpdateOnProvisionedProduct":"String"}}`.
const RESOURCE_UPDATE_PARAMETERS_VERSION: &str = "2.0";

/// The `Version` a `STACKSET` constraint's parameters carry. Its documented syntax is
/// `{"Version": "String", "Properties": {…}}` with no value named for it, so the value is the
/// one Service Catalog really stores for a constraint CloudFormation created — read off the
/// recorded `ConstraintParameters` of an `AWS::ServiceCatalog::StackSetConstraint` a stack
/// deployed (in the behavioral corpus `simparity-behavioral-aws-v1`, check
/// `cloudformation__servicecatalog.deploy-servicecatalog-stackset-constraint-round-trip`,
/// whose read of the constraint carries `{"Version": "2.0", "Properties": {…}}`).
const STACK_SET_PARAMETERS_VERSION: &str = "2.0";

/// The member a versioned parameter document carries its own values under, shared by the
/// resource-update and the stack-set constraints.
const PARAMETERS_PROPERTIES_MEMBER: &str = "Properties";
const PARAMETERS_VERSION_MEMBER: &str = "Version";

/// WHICH constraint a declaration is: the one reading of the five type names, so the create,
/// the update, the read and the catalogue of declarable types cannot disagree about which
/// `ConstraintType` a declared type carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::ServiceCatalog::LaunchRoleConstraint` — the `LAUNCH` constraint, which names the
    /// role Service Catalog provisions the product with.
    LaunchRole,
    /// `AWS::ServiceCatalog::LaunchNotificationConstraint` — the `NOTIFICATION` constraint,
    /// which names the Amazon SNS topics a launch notifies.
    LaunchNotification,
    /// `AWS::ServiceCatalog::LaunchTemplateConstraint` — the `TEMPLATE` constraint, whose
    /// parameters ARE the rules document the declaration states.
    LaunchTemplate,
    /// `AWS::ServiceCatalog::ResourceUpdateConstraint` — the `RESOURCE_UPDATE` constraint,
    /// which says whether a provisioned product's tags may be updated.
    ResourceUpdate,
    /// `AWS::ServiceCatalog::StackSetConstraint` — the `STACKSET` constraint, which names the
    /// accounts, the Regions and the roles a product's stack set is launched into.
    StackSet,
}

impl Kind {
    /// Which constraint `resource_type` declares, or `None` for a type that is none of them.
    pub(in crate::state) fn of(resource_type: &str) -> Option<Self> {
        match resource_type {
            SERVICECATALOG_LAUNCH_ROLE_CONSTRAINT => Some(Self::LaunchRole),
            SERVICECATALOG_LAUNCH_NOTIFICATION_CONSTRAINT => Some(Self::LaunchNotification),
            SERVICECATALOG_LAUNCH_TEMPLATE_CONSTRAINT => Some(Self::LaunchTemplate),
            SERVICECATALOG_RESOURCE_UPDATE_CONSTRAINT => Some(Self::ResourceUpdate),
            SERVICECATALOG_STACK_SET_CONSTRAINT => Some(Self::StackSet),
            _ => None,
        }
    }

    /// The `ConstraintType` the create carries for this kind — the five values that member
    /// publishes (`smithy_query(query="doc",shape="ConstraintDetail",member="Type")`).
    fn constraint_type(self) -> &'static str {
        match self {
            Self::LaunchRole => "LAUNCH",
            Self::LaunchNotification => "NOTIFICATION",
            Self::LaunchTemplate => "TEMPLATE",
            Self::ResourceUpdate => "RESOURCE_UPDATE",
            Self::StackSet => "STACKSET",
        }
    }

    /// Every property the declaring type publishes, so a declaration stating one outside the
    /// set is REFUSED rather than reported as created without it.
    ///
    /// The pair every constraint is about and its description are shared by all five; what
    /// differs is the properties its own `Parameters` document is built out of.
    pub(in crate::state) fn properties(self) -> &'static [&'static str] {
        match self {
            Self::LaunchRole => &[
                "AcceptLanguage",
                "Description",
                "LocalRoleName",
                "PortfolioId",
                "ProductId",
                "RoleArn",
            ],
            Self::LaunchNotification => &[
                "AcceptLanguage",
                "Description",
                "NotificationArns",
                "PortfolioId",
                "ProductId",
            ],
            Self::LaunchTemplate => &[
                "AcceptLanguage",
                "Description",
                "PortfolioId",
                "ProductId",
                "Rules",
            ],
            Self::ResourceUpdate => &[
                "AcceptLanguage",
                "Description",
                "PortfolioId",
                "ProductId",
                "TagUpdateOnProvisionedProduct",
            ],
            Self::StackSet => &[
                "AccountList",
                "AcceptLanguage",
                "AdminRole",
                "Description",
                "ExecutionRole",
                "PortfolioId",
                "ProductId",
                "RegionList",
                "StackInstanceControl",
            ],
        }
    }

    /// The `Parameters` document this kind of constraint carries, built out of the declared
    /// properties: the JSON TEXT that member takes, in the syntax its own documentation gives
    /// for this `Type`.
    ///
    /// A `TEMPLATE` constraint is the one whose parameters ARE a declared property — its
    /// `Rules` document — so that document is rendered as the text rather than wrapped. A
    /// property the declaration leaves out contributes nothing, so what reaches Service
    /// Catalog is what the declaration said and nothing invented; that service's own
    /// validation is what refuses a document missing what the kind requires.
    fn parameters(self, declared: &Map<String, Value>) -> String {
        let document = match self {
            Self::LaunchRole => named_members(declared, &["RoleArn", "LocalRoleName"]),
            Self::LaunchNotification => named_members(declared, &["NotificationArns"]),
            // The rules document itself, in either spelling a template gives one: the text, or
            // an inline mapping a YAML template leaves behind ([`document_text`]).
            Self::LaunchTemplate => {
                return declared
                    .get("Rules")
                    .and_then(document_text)
                    .unwrap_or_default()
            }
            Self::ResourceUpdate => versioned_members(
                RESOURCE_UPDATE_PARAMETERS_VERSION,
                named_members(declared, &["TagUpdateOnProvisionedProduct"]),
            ),
            Self::StackSet => versioned_members(
                STACK_SET_PARAMETERS_VERSION,
                named_members(
                    declared,
                    &[
                        "AccountList",
                        "AdminRole",
                        "ExecutionRole",
                        "RegionList",
                        "StackInstanceControl",
                    ],
                ),
            ),
        };
        Value::Object(document).to_string()
    }

    /// The properties this kind's `Parameters` document carries, read back out of it for drift
    /// detection — the inverse of [`Kind::parameters`].
    fn declared_from(self, parameters: &str) -> Map<String, Value> {
        let mut properties = Map::new();
        if matches!(self, Self::LaunchTemplate) {
            // The whole document IS the `Rules` property, and a template may have written it
            // as the document rather than as its text, so it is reported as the document where
            // it parses as one and as the text otherwise.
            let rules = serde_json::from_str::<Value>(parameters)
                .unwrap_or_else(|_| Value::String(parameters.to_string()));
            properties.insert("Rules".to_string(), rules);
            return properties;
        }
        let Ok(Value::Object(document)) = serde_json::from_str::<Value>(parameters) else {
            return properties;
        };
        let carried = match self {
            Self::ResourceUpdate | Self::StackSet => match document.get(PARAMETERS_PROPERTIES_MEMBER)
            {
                Some(Value::Object(inner)) => inner.clone(),
                _ => Map::new(),
            },
            _ => document,
        };
        for (member, value) in carried {
            properties.insert(member, value);
        }
        properties
    }
}

/// Create the constraint one of the five `AWS::ServiceCatalog::*Constraint` types declares, in
/// Service Catalog itself — so a client that deployed the stack reads it back through that
/// service's own `DescribeConstraint` under the `cons-…` id the stack published, and finds it
/// among `ListConstraintsForPortfolio`'s answer for the portfolio it governs.
///
/// The pair and the description are the create's own members; the rest of the declaration is
/// the `Parameters` document this kind of constraint takes ([`Kind::parameters`]).
pub(super) async fn create_service_catalog_constraint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, kind.properties())?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, CONSTRAINT_MEMBERS, &mut request);
    request.insert(
        TYPE_MEMBER.to_string(),
        Value::String(kind.constraint_type().to_string()),
    );
    request.insert(
        PARAMETERS_MEMBER.to_string(),
        Value::String(kind.parameters(&properties)),
    );
    request.insert(
        IDEMPOTENCY_TOKEN_MEMBER.to_string(),
        Value::String(idempotency_token(resource)),
    );
    let answered =
        call_service_catalog(ctx, region, CREATE_CONSTRAINT, &Value::Object(request)).await?;
    let id = answered
        .get(CONSTRAINT_DETAIL_MEMBER)
        .and_then(|detail| reported_text(detail, CONSTRAINT_ID_MEMBER))
        .unwrap_or_default();
    if id.is_empty() {
        return Err(minted_nothing(resource, "constraint"));
    }
    Ok(Created {
        physical_resource_id: Some(id),
        attributes: BTreeMap::new(),
    })
}

/// Apply a changed declaration to the constraint the stack created, through `UpdateConstraint`
/// — the one call that changes a constraint that exists.
///
/// It takes the constraint's DESCRIPTION and its PARAMETERS addressed by the id Service
/// Catalog minted, so a changed declaration of either reaches that constraint rather than
/// replacing it. The pair a constraint is about is no member of it, which is why a declaration
/// restating the portfolio or the product replaces the resource
/// ([`super::super::template::replacement_properties`]) instead of reaching here.
pub(super) async fn update_service_catalog_constraint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_declaration(resource, declared, kind.properties())?;
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    request.insert(
        ID_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(description) = properties.get(DESCRIPTION_MEMBER) {
        request.insert(DESCRIPTION_MEMBER.to_string(), description.clone());
    }
    request.insert(
        PARAMETERS_MEMBER.to_string(),
        Value::String(kind.parameters(&properties)),
    );
    call_service_catalog(ctx, region, UPDATE_CONSTRAINT, &Value::Object(request)).await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Delete the constraint a stack created, by the id it was created under — this resource's
/// physical id. One Service Catalog no longer holds is already in the state the delete asks
/// for.
pub(super) async fn delete_service_catalog_constraint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    super::service_catalog::delete_by_id(ctx, region, DELETE_CONSTRAINT, physical_resource_id)
        .await
}

/// The constraint's configuration as Service Catalog reports it, for drift detection:
/// `DescribeConstraint`'s own record, read by the id the stack published, projected onto the
/// property names the declaring type states those values as — the pair and the description off
/// the record itself, and the kind's own properties out of the `Parameters` document
/// ([`Kind::declared_from`]). One it no longer holds was deleted, which is what `None`
/// reports.
pub(super) async fn describe_service_catalog_constraint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) = read_by_id(ctx, region, DESCRIBE_CONSTRAINT, physical_resource_id).await?
    else {
        return Ok(None);
    };
    let detail = answered
        .get(CONSTRAINT_DETAIL_MEMBER)
        .cloned()
        .unwrap_or(Value::Null);
    let mut properties = match reported_as_properties(
        &detail,
        &[
            ("Description", "Description"),
            ("PortfolioId", "PortfolioId"),
            ("ProductId", "ProductId"),
        ],
    ) {
        Value::Object(properties) => properties,
        _ => Map::new(),
    };
    if let Some(parameters) = reported_text(&answered, CONSTRAINT_PARAMETERS_MEMBER) {
        for (property, value) in kind.declared_from(&parameters) {
            properties.insert(property, value);
        }
    }
    Ok(Some(Value::Object(properties)))
}

/// The properties every constraint type publishes that ARE `CreateConstraint` members of the
/// same name: the portfolio and the product the rule is about, the description, and the
/// language a refusal is worded in.
const CONSTRAINT_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    ("Description", DESCRIPTION_MEMBER),
    ("PortfolioId", PORTFOLIO_ID_MEMBER),
    ("ProductId", PRODUCT_ID_MEMBER),
];

/// The members `named` picks out of a declaration, each under its own name and each passed
/// through as the template wrote it — a list stays a list, a scalar stays a scalar. A member
/// the declaration does not carry contributes nothing.
fn named_members(declared: &Map<String, Value>, named: &[&str]) -> Map<String, Value> {
    let mut document = Map::new();
    for member in named {
        if let Some(value) = declared.get(*member) {
            document.insert((*member).to_string(), value.clone());
        }
    }
    document
}

/// One parameter document in the VERSIONED form two of the kinds take:
/// `{"Version": …, "Properties": {…}}`.
fn versioned_members(version: &str, properties: Map<String, Value>) -> Map<String, Value> {
    let mut document = Map::new();
    document.insert(
        PARAMETERS_VERSION_MEMBER.to_string(),
        Value::String(version.to_string()),
    );
    document.insert(
        PARAMETERS_PROPERTIES_MEMBER.to_string(),
        Value::Object(properties),
    );
    document
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every one of the five types is a type a template may DECLARE and a type something
    /// PROVISIONS: a registered type the catalogue of recognised types does not carry would be
    /// refused at submit with "Unrecognized resource types", and a recognised type with no
    /// provisioner would deploy as declared-only — a constraint id that resolves to nothing in
    /// the service that is supposed to hold it.
    const EVERY_CONSTRAINT_TYPE: &[&str] = &[
        SERVICECATALOG_LAUNCH_ROLE_CONSTRAINT,
        SERVICECATALOG_LAUNCH_NOTIFICATION_CONSTRAINT,
        SERVICECATALOG_LAUNCH_TEMPLATE_CONSTRAINT,
        SERVICECATALOG_RESOURCE_UPDATE_CONSTRAINT,
        SERVICECATALOG_STACK_SET_CONSTRAINT,
    ];

    #[test]
    fn every_constraint_type_is_recognized_and_provisioned() {
        for resource_type in EVERY_CONSTRAINT_TYPE {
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

    /// The `Parameters` document each kind builds is the syntax that member's own
    /// documentation gives for its `Type`, round-tripped back to the properties the declaring
    /// type states.
    #[test]
    fn parameters_carry_the_declared_properties() {
        let cases: &[(Kind, Value, &str)] = &[
            (
                Kind::LaunchRole,
                serde_json::json!({ "RoleArn": "arn:aws:iam::123456789012:role/Launch" }),
                "RoleArn",
            ),
            (
                Kind::LaunchNotification,
                serde_json::json!({ "NotificationArns": ["arn:aws:sns:us-east-1:1:Topic"] }),
                "NotificationArns",
            ),
            (
                Kind::ResourceUpdate,
                serde_json::json!({ "TagUpdateOnProvisionedProduct": "ALLOWED" }),
                "TagUpdateOnProvisionedProduct",
            ),
            (
                Kind::StackSet,
                serde_json::json!({
                    "AccountList": ["123456789012"],
                    "RegionList": ["us-east-1"],
                    "AdminRole": "arn:aws:iam::123456789012:role/Admin",
                    "ExecutionRole": "SCStackSetExecutionRole",
                }),
                "AccountList",
            ),
        ];
        for (kind, declared, property) in cases {
            let members = declared.as_object().cloned().unwrap_or_default();
            let parameters = kind.parameters(&members);
            let read_back = kind.declared_from(&parameters);
            assert_eq!(
                read_back.get(*property),
                members.get(*property),
                "case {kind:?}: expected {property} to round-trip through {parameters}, it did \
                 not"
            );
        }
    }

    /// A `TEMPLATE` constraint's parameters ARE its rules document, in either spelling a
    /// template gives one.
    #[test]
    fn template_constraint_parameters_are_the_rules_document() {
        let cases: &[(&str, Value)] = &[
            ("an inline document", serde_json::json!({ "Rules": { "Rule": {} } })),
            ("the text of one", serde_json::json!({ "Rules": "{\"Rule\":{}}" })),
        ];
        for (case, declared) in cases {
            let members = declared.as_object().cloned().unwrap_or_default();
            let parameters = Kind::LaunchTemplate.parameters(&members);
            assert_eq!(
                serde_json::from_str::<Value>(&parameters).ok(),
                Some(serde_json::json!({ "Rule": {} })),
                "case {case:?}: expected the rules document, got {parameters:?}"
            );
        }
    }
}
