// SPDX-License-Identifier: CC0-1.0

//! `AWS::Logs::LogGroup`, `AWS::Logs::LogStream`, `AWS::Logs::MetricFilter`,
//! `AWS::Logs::SubscriptionFilter` and `AWS::Logs::ResourcePolicy`: the log group a stack
//! declares, the stream inside it, the metric and subscription filters on it, and the
//! account-scoped resource policy that lets another service write into the account's groups,
//! each created in Amazon CloudWatch Logs itself.
//!
//! A log group's transformer is managed through its own Logs APIs in [`transformer`].
//!
//! This is the per-type half of provisioning for six resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives
//! in its own module beside [`super::cognito_identity_pool`] for the reason that module
//! records — the catalogue file is far past the length a change to this repository may
//! touch — and is reached through the same seam ([`super::Owner`]).
//!
//! ## Why the resources are really created
//!
//! A log group is a handle every other API of its owning service takes: `PutMetricFilter`,
//! `PutRetentionPolicy`, `CreateLogStream`, `PutLogEvents`, `DescribeLogStreams` and
//! `TagResource` each address a group by the NAME CloudFormation decided for it, and each
//! answers `ResourceNotFoundException` for a name CloudWatch Logs holds nothing under. So a
//! stack that reported a log group created while nothing created it publishes a name that
//! resolves to nothing: the metric filter the next template declares on it cannot be put,
//! and the stream it declares inside it cannot be made. The same holds one level down — a
//! stream exists only inside the group that holds it, and a filter only on the group it
//! filters — which is why all four types are provisioned here rather than left
//! declared-only. A SUBSCRIPTION filter is the case where the difference is a delivery: the
//! filter is what forwards the group's matching events to its destination, so a stack that
//! reported one created while nothing put it leaves a group with no filter to reconcile
//! against and a destination nothing ever reaches.
//!
//! ## The properties
//!
//! `AWS::Logs::LogGroup`'s properties are four members of `CreateLogGroup` under the same
//! names up to case (`DeletionProtectionEnabled`, `KmsKeyId`, `LogGroupClass`, `Tags`, beside
//! the `LogGroupName` the group is created under) plus three settings that owning service
//! applies through a CALL OF ITS OWN on the group that now exists, each of which is made here
//! so the group ends up configured as the declaration asks:
//!
//! * `RetentionInDays` is `PutRetentionPolicy` ("Sets the retention of the specified log
//!   group");
//! * `DataProtectionPolicy` is `PutDataProtectionPolicy`;
//! * `FieldIndexPolicies` is `PutIndexPolicy`, one call per policy the list carries.
//!
//! The group's `DeletionProtectionEnabled` travels with the create and is turned on and off on
//! the group that exists with `PutLogGroupDeletionProtection` ("enables or disables deletion
//! protection for the specified log group"), so a stack can flip it without replacing the
//! group — and while it is ON, that service refuses the group's removal, which is what leaves
//! a stack that declared the protection unable to delete the group it owns
//! ([`refused_removal`] words that refusal as the provider raises it).
//!
//! `AWS::Logs::LogStream`'s two properties are `CreateLogStream`'s own members, and
//! `AWS::Logs::MetricFilter`'s are `PutMetricFilter`'s — that one call being documented
//! "Creates or updates a metric filter", so it is this type's update as well as its create.
//! The one property spelled differently on the two sides is a transformation's `Dimensions`,
//! a `[{Key, Value}]` list in the template against the MAP the API's own
//! `MetricTransformation$dimensions` takes ([`metric_transformations`]).
//!
//! `AWS::Logs::SubscriptionFilter`'s properties are `PutSubscriptionFilter`'s own members
//! under the same names up to case — that call being "Creates or updates a subscription
//! filter", so it serves this type's create and its in-place update alike — and the filter
//! it configures is what forwards the group's matching events to the destination the
//! declaration names.
//!
//! `AWS::Logs::ResourcePolicy`'s two properties are `PutResourcePolicy`'s own members for an
//! ACCOUNT-scoped policy — the `PolicyName` such a policy is identified by and the
//! `PolicyDocument` it is — that call being "Creates or updates a resource policy allowing
//! other Amazon Web Services services to put log events to this account", so it too serves
//! this type's create and its in-place update alike ([`put_resource_policy`]).
//!
//! A declared property none of those calls carries is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its
//! declaration asked for is the shallow success these arms exist to avoid.
//!
//! ## A child moved to another group
//!
//! A stream, a metric filter and a subscription filter each exist INSIDE the log group their
//! `LogGroupName` names, and no call of that service moves one to another group: the
//! property is one of the type's "Update requires: Replacement" ones, so a declaration
//! naming a different group is applied by REPLACING the resource — the child is made in the
//! group now declared and the one it replaced is taken out of the group it was in
//! ([`replace_in_another_group`]) — rather than reported as a change nothing applied.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{call_json_rpc, storable_tags, Created, Readiness, Refusal, Removal, AWS_JSON_1_1};
use crate::state::StoredResource;

mod transformer;

/// The resource types this module provisions.
pub(crate) const LOGS_TRANSFORMER: &str = "AWS::Logs::Transformer";
pub(crate) const LOGS_LOG_GROUP: &str = "AWS::Logs::LogGroup";
pub(crate) const LOGS_LOG_STREAM: &str = "AWS::Logs::LogStream";
pub(crate) const LOGS_METRIC_FILTER: &str = "AWS::Logs::MetricFilter";
pub(crate) const LOGS_SUBSCRIPTION_FILTER: &str = "AWS::Logs::SubscriptionFilter";
pub(crate) const LOGS_RESOURCE_POLICY: &str = "AWS::Logs::ResourcePolicy";

/// The SigV4 signing name of the service that owns them, which is what routes the in-process
/// call to Amazon CloudWatch Logs's own handlers (that model's `sigv4Name`/`endpointPrefix`,
/// `smithy_query(query="service_info")`).
const LOGS_SIGNING_NAME: &str = "logs";

/// The service shape an awsJson `X-Amz-Target` names the operation under (that model's
/// service shape `Logs_20140328`). It speaks `awsJson1_1`.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The error code CloudWatch Logs answers for a group, stream or filter it does not hold
/// (`ResourceNotFoundException`, the modelled refusal of its reads, writes and deletes),
/// which is what says a delete has nothing left to remove and a read has nothing to report.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the
/// same one the catalogue's arms use for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that states none of a required property.
const MISSING_PROPERTY: &str = "InvalidRequest";

/// The code a refusal of the REQUEST ITSELF carries — one this provider raised before it made
/// any call, which is the class a refused request falls in ([`super::handler_error_code`]).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The member a filter put carries the filter's name on, as that call's own model spells it
/// (`PutMetricFilter$filterName` and `PutSubscriptionFilter$filterName`, both targeting
/// `FilterName`, `@length` 1..512, `@pattern ^[^:*]*$`).
const FILTER_NAME_MEMBER: &str = "filterName";

/// The expression that member's value must match, as the request validator STATES it: the
/// class without the anchors it does not quote.
const FILTER_NAME_PATTERN: &str = "[^:*]*";

/// The characters that expression excludes — a colon and a star, anywhere in the name.
const FILTER_NAME_EXCLUDES: [char; 2] = [':', '*'];

/// Which Logs resource the stack declares.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::Logs::LogGroup`.
    LogGroup,
    /// `AWS::Logs::LogStream`.
    LogStream,
    /// `AWS::Logs::MetricFilter`.
    MetricFilter,
    /// `AWS::Logs::SubscriptionFilter`.
    SubscriptionFilter,
    /// `AWS::Logs::ResourcePolicy`.
    ResourcePolicy,
    /// `AWS::Logs::Transformer`.
    Transformer,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        LOGS_LOG_GROUP => Some(Kind::LogGroup),
        LOGS_LOG_STREAM => Some(Kind::LogStream),
        LOGS_METRIC_FILTER => Some(Kind::MetricFilter),
        LOGS_SUBSCRIPTION_FILTER => Some(Kind::SubscriptionFilter),
        LOGS_RESOURCE_POLICY => Some(Kind::ResourcePolicy),
        LOGS_TRANSFORMER => Some(Kind::Transformer),
        _ => None,
    }
}

/// The property naming the group a stream belongs to and a filter is put on, which is also
/// the group's own name property.
const LOG_GROUP_NAME: &str = "LogGroupName";

/// The property stating the class a group is created under, which is `CreateLogGroup`'s own
/// `logGroupClass` member and fixed from the moment that call answers
/// ([`class_cannot_change`]).
const LOG_GROUP_CLASS: &str = "LogGroupClass";

/// The properties `AWS::Logs::LogGroup` publishes. Every one is applied: the four
/// `CreateLogGroup` carries, and the three the owning service applies with a call of its own
/// ([`group_settings`]).
const LOG_GROUP_PROPERTIES: &[&str] = &[
    "DataProtectionPolicy",
    DELETION_PROTECTION_ENABLED,
    "FieldIndexPolicies",
    "KmsKeyId",
    LOG_GROUP_CLASS,
    "LogGroupName",
    "RetentionInDays",
    "Tags",
];

/// The property that keeps the group from being destroyed: `CreateLogGroup`'s own
/// `deletionProtectionEnabled` — "when enabled on a log group, deletion protection blocks all
/// deletion operations until it is explicitly disabled" — which `PutLogGroupDeletionProtection`
/// ("enables or disables deletion protection for the specified log group") is what changes on
/// the group that exists.
const DELETION_PROTECTION_ENABLED: &str = "DeletionProtectionEnabled";

/// Every property `AWS::Logs::LogStream` publishes: the group that holds the stream, and the
/// stream's own name.
const LOG_STREAM_PROPERTIES: &[&str] = &["LogGroupName", "LogStreamName"];

/// Every property `AWS::Logs::MetricFilter` publishes, each a member of `PutMetricFilter`
/// under the same name up to case.
///
/// Visible to the whole of this service's state module because the PRE-DEPLOYMENT stage holds
/// a declaration of this type to the same set
/// ([`crate::state::property_validation::declared_properties`]): the properties the type HAS
/// are the properties this provider applies, so the two cannot drift.
pub(in crate::state) const METRIC_FILTER_PROPERTIES: &[&str] = &[
    "ApplyOnTransformedLogs",
    "FilterName",
    METRIC_FILTER_PATTERN,
    "LogGroupName",
    METRIC_TRANSFORMATIONS,
];

/// The property stating WHAT the filter matches, which is `PutMetricFilter`'s own
/// `filterPattern` member — "a filter pattern for extracting metric data out of ingested log
/// events" — and a property the type publishes "Required: Yes".
pub(in crate::state) const METRIC_FILTER_PATTERN: &str = "FilterPattern";

/// The property carrying the transformations the filter publishes its matches as, which is
/// `PutMetricFilter`'s own `metricTransformations` list.
pub(in crate::state) const METRIC_TRANSFORMATIONS: &str = "MetricTransformations";

/// Every member one `MetricTransformation` publishes, each a member of the API's own
/// `MetricTransformation` shape up to case except [`TRANSFORMATION_DIMENSIONS`], which the
/// template writes as a `[{Key, Value}]` list against the map that shape takes
/// ([`metric_transformations`] carries them onto the call).
pub(in crate::state) const METRIC_TRANSFORMATION_MEMBERS: &[&str] = &[
    "DefaultValue",
    TRANSFORMATION_DIMENSIONS,
    "MetricName",
    "MetricNamespace",
    "MetricValue",
    "Unit",
];

/// The member of a transformation carrying the dimensions its metric is published with.
pub(in crate::state) const TRANSFORMATION_DIMENSIONS: &str = "Dimensions";

/// Every member one `Dimension` of a transformation publishes: the dimension's name, and the
/// field of the log event its value is taken from ([`declared_dimensions`] reads the pair).
pub(in crate::state) const DIMENSION_MEMBERS: &[&str] = &[DIMENSION_KEY, DIMENSION_VALUE];

/// The two members that pair is spelled with.
const DIMENSION_KEY: &str = "Key";
const DIMENSION_VALUE: &str = "Value";

/// Every property `AWS::Logs::SubscriptionFilter` publishes, each a member of
/// `PutSubscriptionFilter` under the same name up to case
/// (`smithy_query(query="operation",operation="PutSubscriptionFilter")`).
const SUBSCRIPTION_FILTER_PROPERTIES: &[&str] = &[
    "ApplyOnTransformedLogs",
    "DestinationArn",
    "Distribution",
    "FilterName",
    "FilterPattern",
    "LogGroupName",
    "RoleArn",
];

/// The property carrying the policy itself, which is `PutResourcePolicy`'s own
/// `policyDocument` member — "the new policy. This is formatted as a JSON string" — while a
/// template writes the policy as the JSON object it is ([`policy_document`]).
const POLICY_DOCUMENT: &str = "PolicyDocument";

/// The property naming the policy, which is `PutResourcePolicy`'s own `policyName` member
/// and the whole identity of an account-scoped policy — so it is this resource's physical id
/// (`crate::state::template::declared_name_property`) and what `Ref` returns.
const POLICY_NAME: &str = "PolicyName";

/// Every property `AWS::Logs::ResourcePolicy` publishes: the policy's name and the document
/// it is. Both are `PutResourcePolicy`'s own members under the same names up to case.
const RESOURCE_POLICY_PROPERTIES: &[&str] = &[POLICY_DOCUMENT, POLICY_NAME];

/// Create the resource one of these types declares, in Amazon CloudWatch Logs itself — so a
/// client that deployed the stack can pass `!Ref <group>` straight to `PutMetricFilter` or
/// `PutLogEvents` and read the stream and the filter back with that service's own reads.
///
/// A type whose owning call is a PUT documented "creates or updates" has its identifier PROBED
/// first ([`create_is_an_upsert`]): such a call refuses no name that is already in use, so
/// without the probe a stack would report a resource it merely TOOK OVER from whoever owns it —
/// and its own rollback would then delete that resource. A group and a stream need no probe:
/// `CreateLogGroup` and `CreateLogStream` refuse a second create themselves
/// (`ResourceAlreadyExistsException`), which is the refusal this one states in CloudFormation's
/// own words.
///
/// A probe the owning service REFUSES establishes nothing about whether the resource is
/// already there, so it does not stand in for the create: the put is sent, and what the
/// resource reports is that service's answer to the CALL THAT CREATES IT — the one the
/// declaration describes — rather than a refusal of a read, which is addressed by members of
/// its own (`filterNamePrefix` against the `filterName` the put carries).
///
/// The REQUEST each of these calls would carry is validated FIRST ([`refused_request`]),
/// before the probe and before anything is sent.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    if let Some(refusal) = refused_request(kind, resource) {
        return Err(refusal);
    }
    if create_is_an_upsert(kind)
        && actual_configuration(ctx, region, kind, resource)
            .await
            .ok()
            .flatten()
            .is_some()
    {
        return Err(crate::state::provisioner::already_in_use(resource));
    }
    match kind {
        Kind::Transformer => transformer::put(ctx, region, resource, &resource.properties).await,
        Kind::LogGroup => create_log_group(ctx, region, resource, propagated).await,
        // Neither a stream nor a metric filter is taggable: CloudWatch Logs tags a log
        // group (and a destination), so there is no call that could carry a tag to either,
        // and CloudFormation propagates none to a resource type that is not taggable.
        Kind::LogStream => create_log_stream(ctx, region, resource, &resource.properties).await,
        Kind::MetricFilter => put_metric_filter(ctx, region, resource, &resource.properties).await,
        // Nor is a subscription filter, for the same reason.
        Kind::SubscriptionFilter => {
            put_subscription_filter(ctx, region, resource, &resource.properties).await
        }
        // Nor is an account-scoped resource policy: CloudWatch Logs tags no policy.
        Kind::ResourcePolicy => {
            put_resource_policy(ctx, region, resource, &resource.properties).await
        }
    }
}

/// Whether the REQUEST the provider of `kind` would build for `resource` is one it refuses
/// before it reaches the owning service, and the sentence it raises for it.
///
/// A provider builds its call's request through its SDK, which holds every member to the
/// constraints that call's model declares: a value outside one is raised WHERE THE REQUEST IS
/// BUILT and no call is made at all. So there is no answer of the owning service to report, no
/// status and no request id to quote beside it, and the resource fails carrying that
/// validator's own envelope and clause — the value it rejected, the MEMBER of the call it was
/// built onto, and the requirement it missed. (The owning service's OWN validator refuses the
/// same value with the same clause and no value in it, which is what a client calling that
/// service directly reads; the value is quoted by the validator that holds the request here.)
///
/// The one member these providers build from a value the TEMPLATE chooses and the call's model
/// constrains is a filter's NAME: `PutMetricFilter` and `PutSubscriptionFilter` each carry it
/// on `filterName` ([`FILTER_NAME_MEMBER`]), whose class excludes the two characters
/// [`FILTER_NAME_EXCLUDES`] names anywhere in the value. Every other member of those requests
/// is either a document the owning service alone can judge or a value CloudFormation itself
/// decided.
fn refused_request(kind: Kind, resource: &StoredResource) -> Option<Refusal> {
    match kind {
        Kind::MetricFilter | Kind::SubscriptionFilter => (),
        Kind::LogGroup | Kind::LogStream | Kind::ResourcePolicy | Kind::Transformer => return None,
    }
    let name = resource.physical_resource_id.as_str();
    if !name.contains(FILTER_NAME_EXCLUDES) {
        return None;
    }
    Some(Refusal {
        code: INVALID_REQUEST.to_string(),
        message: format!(
            "1 validation error detected: Value '{name}' at '{FILTER_NAME_MEMBER}' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: \
             {FILTER_NAME_PATTERN}"
        ),
    })
}

/// Whether the call that creates a resource of `kind` is an UPSERT — one documented to create
/// OR update what it is given, so it refuses no identifier that is already in use.
///
/// `PutMetricFilter` "creates or updates a metric filter", `PutSubscriptionFilter` "creates or
/// updates a subscription filter" and `PutResourcePolicy` "creates or updates a resource
/// policy", so each of those three identifiers has to be probed before the put is sent
/// ([`create`]). A log group's and a log stream's creates are `CreateLogGroup` and
/// `CreateLogStream`, which refuse a name already in use themselves.
fn create_is_an_upsert(kind: Kind) -> bool {
    match kind {
        Kind::MetricFilter
        | Kind::SubscriptionFilter
        | Kind::ResourcePolicy
        | Kind::Transformer => true,
        Kind::LogGroup | Kind::LogStream => false,
    }
}

/// Put the ACCOUNT-SCOPED resource policy an `AWS::Logs::ResourcePolicy` declares, in Amazon
/// CloudWatch Logs itself.
///
/// `PutResourcePolicy` "creates or updates a resource policy allowing other Amazon Web
/// Services services to put log events to this account", and a request that names no
/// `resourceArn` is exactly the account-scoped policy this type declares — the policy is
/// identified by its `policyName`, which is this resource's physical id, so one call serves
/// the type's create and its in-place update alike (`declared` is the document in force,
/// which on an update is the new declaration rather than the one the record carries).
///
/// Why it is really put: such a policy is what AUTHORIZES another service to write into the
/// account's log groups, and every service that delivers logs is refused by the group whose
/// policies grant it nothing — an Amazon OpenSearch Service domain's `LogPublishingOptions`
/// is the case, refused unless the destination group's policies let `es.amazonaws.com` open
/// a stream and put events. A stack that reported this resource created while nothing put the
/// policy leaves the account granting nothing, so the very resource the template declares
/// the grant FOR is refused and the stack rolls back.
async fn put_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        declared,
        &resource.resource_type,
        RESOURCE_POLICY_PROPERTIES,
    )?;
    let document = declared
        .get(POLICY_DOCUMENT)
        .filter(|value| !value.is_null())
        .map(policy_document)
        .filter(|document| !document.is_empty())
        .ok_or_else(|| missing(resource, POLICY_DOCUMENT))?;
    let request = serde_json::json!({
        "policyName": resource.physical_resource_id.clone(),
        "policyDocument": document,
    });
    call_logs(
        ctx,
        region,
        Kind::ResourcePolicy,
        "PutResourcePolicy",
        &request,
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Create the group an `AWS::Logs::LogGroup` declares, then put the settings its owning
/// service applies with a call of its own on the group that now exists.
///
/// A setting that service REFUSES fails the resource, and the group created on the way there
/// is deleted again: a log group reported created without the retention, the data-protection
/// policy or the field indexes its declaration asked for is configured differently from the
/// template, which is exactly what this arm exists to avoid.
async fn create_log_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        &resource.properties,
        &resource.resource_type,
        LOG_GROUP_PROPERTIES,
    )?;
    let name = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert("logGroupName".to_string(), Value::String(name.clone()));
    for (property, member) in [("KmsKeyId", "kmsKeyId"), (LOG_GROUP_CLASS, "logGroupClass")] {
        if let Some(value) = declared_text(&resource.properties, property) {
            request.insert(member.to_string(), Value::String(value));
        }
    }
    // ...and the group is created WITH its deletion protection, which is the create's own
    // member: "use this parameter to enable deletion protection for the new log group", whose
    // default is a group created without it, so a declaration that states none sends none.
    if let Some(protected) = resource
        .properties
        .get(DELETION_PROTECTION_ENABLED)
        .and_then(declared_flag)
    {
        request.insert(
            "deletionProtectionEnabled".to_string(),
            Value::Bool(protected),
        );
    }
    // The group carries the tags its declaration asks for plus the ones CloudFormation gives
    // the resource, as `CreateLogGroup`'s own `tags` map — the three records CloudFormation
    // keeps about a resource it provisioned among them ([`super::is_stack_provenance_tag`]).
    // Those three sit in the namespace this service documents as AWS's own ("Do not use the
    // `aws:` prefix in your tag names or values because it is reserved for Amazon Web Services
    // use"), and that is exactly why they travel: the namespace is refused to a CALLER, on the
    // tagging calls that take a caller's own tag set (`TagResource`, `TagLogGroup`), while
    // these are CloudFormation's to set and the create this provider makes is the request they
    // are set through. Every OTHER reserved key is left off ([`super::storable_tags`]).
    let tags = storable_tags(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            "tags".to_string(),
            Value::Object(
                tags.into_iter()
                    .map(|(key, value)| (key, Value::String(value)))
                    .collect(),
            ),
        );
    }
    call_logs(
        ctx,
        region,
        Kind::LogGroup,
        "CreateLogGroup",
        &Value::Object(request),
    )
    .await?;
    if let Err(refusal) = group_settings(ctx, region, &name, &resource.properties).await {
        // Nothing half-configured is left behind for the rollback to find: the group this
        // call created is taken away again before the resource is reported failed.
        let _ = delete_log_group(ctx, region, &name).await;
        return Err(refusal);
    }
    Ok(Created::attributes(BTreeMap::new()))
}

/// Put the declared settings CloudWatch Logs applies through a call of its own on the group
/// `name`: its retention, its data-protection policy and its field-index policies.
///
/// A declaration that states none of them calls nothing. Each call addresses the group by the
/// name it was created under, so what is configured is the group this deployment made.
async fn group_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    if let Some(days) = properties.get("RetentionInDays") {
        let days = retention_days(days).ok_or_else(|| Refusal {
            code: MISSING_PROPERTY.to_string(),
            message: format!(
                "the RetentionInDays property of {LOGS_LOG_GROUP} is a number of days, and \
                 {days} is not one"
            ),
        })?;
        let request = serde_json::json!({
            "logGroupName": name,
            "retentionInDays": days,
        });
        call_logs(ctx, region, Kind::LogGroup, "PutRetentionPolicy", &request).await?;
    }
    if let Some(policy) = properties.get("DataProtectionPolicy") {
        let request = serde_json::json!({
            "logGroupIdentifier": name,
            "policyDocument": policy_document(policy),
        });
        call_logs(
            ctx,
            region,
            Kind::LogGroup,
            "PutDataProtectionPolicy",
            &request,
        )
        .await?;
    }
    for policy in field_index_policies(properties) {
        let request = serde_json::json!({
            "logGroupIdentifier": name,
            "policyDocument": policy_document(&policy),
        });
        call_logs(ctx, region, Kind::LogGroup, "PutIndexPolicy", &request).await?;
    }
    Ok(())
}

/// The `FieldIndexPolicies` a declaration states, as the documents `PutIndexPolicy` is called
/// with one by one. The property is a LIST of policy documents, so a declaration that states
/// a single document rather than a list is read as the one policy it is.
fn field_index_policies(properties: &Value) -> Vec<Value> {
    match properties.get("FieldIndexPolicies") {
        Some(Value::Array(policies)) => policies.clone(),
        Some(Value::Null) | None => Vec::new(),
        Some(policy) => vec![policy.clone()],
    }
}

/// One policy property as the TEXT its owning call takes: both `PutDataProtectionPolicy` and
/// `PutIndexPolicy` take their `policyDocument` as a string, while a template may write the
/// policy as the JSON object it is or as the text of one.
fn policy_document(policy: &Value) -> String {
    match policy {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The `RetentionInDays` a declaration states, as the number `PutRetentionPolicy` takes: a
/// template may write it as a JSON number or as the text a parameter reference resolves to.
fn retention_days(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Create the stream an `AWS::Logs::LogStream` declares, inside the group `declared` names.
///
/// `declared` is the document in force, which on the create of a REPLACEMENT is the new
/// declaration rather than the one the record carries.
async fn create_log_stream(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, LOG_STREAM_PROPERTIES)?;
    let request = serde_json::json!({
        "logGroupName": declared_log_group(declared).ok_or_else(|| missing(resource, LOG_GROUP_NAME))?,
        "logStreamName": resource.physical_resource_id.clone(),
    });
    call_logs(ctx, region, Kind::LogStream, "CreateLogStream", &request).await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Put the filter an `AWS::Logs::SubscriptionFilter` declares on the group its declaration
/// names, so the group's matching events are delivered to the destination it names.
///
/// `PutSubscriptionFilter` "creates or updates a subscription filter", so this one call
/// serves the type's create and its in-place update alike — `declared` is the document in
/// force, which on an update is the new declaration rather than the one the record carries.
/// Every member the call takes is a property of the type under the same name up to case, so
/// each declared one travels and the owning service's own validation judges the filter it
/// would judge for a client's own call.
async fn put_subscription_filter(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(
        declared,
        &resource.resource_type,
        SUBSCRIPTION_FILTER_PROPERTIES,
    )?;
    let mut request = Map::new();
    request.insert(
        "logGroupName".to_string(),
        Value::String(
            declared_log_group(declared).ok_or_else(|| missing(resource, LOG_GROUP_NAME))?,
        ),
    );
    request.insert(
        "filterName".to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    // `filterPattern` is required by the call and by the type, and "" is a pattern — the one
    // that matches every log event — so a declaration that states none is sent as it.
    request.insert(
        "filterPattern".to_string(),
        Value::String(declared_text(declared, "FilterPattern").unwrap_or_default()),
    );
    request.insert(
        "destinationArn".to_string(),
        Value::String(
            declared_text(declared, "DestinationArn")
                .ok_or_else(|| missing(resource, "DestinationArn"))?,
        ),
    );
    for (property, member) in [("RoleArn", "roleArn"), ("Distribution", "distribution")] {
        if let Some(value) = declared_text(declared, property) {
            request.insert(member.to_string(), Value::String(value));
        }
    }
    if let Some(flag) = declared
        .get("ApplyOnTransformedLogs")
        .and_then(declared_flag)
    {
        request.insert("applyOnTransformedLogs".to_string(), Value::Bool(flag));
    }
    call_logs(
        ctx,
        region,
        Kind::SubscriptionFilter,
        "PutSubscriptionFilter",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Put the filter an `AWS::Logs::MetricFilter` declares on the group its declaration names.
///
/// `PutMetricFilter` "creates or updates a metric filter", so this one call serves the type's
/// create and its in-place update alike — `declared` is the document in force, which on an
/// update is the new declaration rather than the one the record carries.
async fn put_metric_filter(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, METRIC_FILTER_PROPERTIES)?;
    let mut request = Map::new();
    request.insert(
        "logGroupName".to_string(),
        Value::String(
            declared_log_group(declared).ok_or_else(|| missing(resource, LOG_GROUP_NAME))?,
        ),
    );
    request.insert(
        "filterName".to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    // `filterPattern` is required by the call and by the type, and "" is a pattern — the one
    // that matches every log event — so a declaration that states none is sent as it.
    request.insert(
        "filterPattern".to_string(),
        Value::String(declared_text(declared, "FilterPattern").unwrap_or_default()),
    );
    request.insert(
        "metricTransformations".to_string(),
        metric_transformations(declared),
    );
    if let Some(flag) = declared
        .get("ApplyOnTransformedLogs")
        .and_then(declared_flag)
    {
        request.insert("applyOnTransformedLogs".to_string(), Value::Bool(flag));
    }
    call_logs(
        ctx,
        region,
        Kind::MetricFilter,
        "PutMetricFilter",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// The `metricTransformations` member of the request, built from the declaration's own list.
///
/// A transformation's members are `MetricTransformation`'s own under the same names up to
/// case, except `Dimensions`: the template writes the `[{Key, Value}]` list every taggable
/// type writes its tags with, while the API's own member is a MAP from dimension name to the
/// field the value is taken from. A member the API does not carry is left out rather than
/// sent, so that service's own validation judges the transformation it would judge for a
/// client's own call.
fn metric_transformations(properties: &Value) -> Value {
    let declared = match properties.get(METRIC_TRANSFORMATIONS) {
        Some(Value::Array(transformations)) => transformations.clone(),
        Some(Value::Null) | None => Vec::new(),
        Some(one) => vec![one.clone()],
    };
    Value::Array(
        declared
            .iter()
            .map(|transformation| {
                let mut carried = Map::new();
                for (property, member) in [
                    ("MetricName", "metricName"),
                    ("MetricNamespace", "metricNamespace"),
                    ("MetricValue", "metricValue"),
                    ("Unit", "unit"),
                ] {
                    if let Some(value) = declared_text(transformation, property) {
                        carried.insert(member.to_string(), Value::String(value));
                    }
                }
                if let Some(default) = transformation.get("DefaultValue").and_then(declared_number)
                {
                    carried.insert("defaultValue".to_string(), default);
                }
                if let Some(dimensions) = declared_dimensions(transformation) {
                    carried.insert("dimensions".to_string(), dimensions);
                }
                Value::Object(carried)
            })
            .collect(),
    )
}

/// The `dimensions` map one declared transformation states, read from the `[{Key, Value}]`
/// list the template writes it as — or from a map, which is what the API itself takes, so a
/// declaration written that way travels as it is.
fn declared_dimensions(transformation: &Value) -> Option<Value> {
    match transformation.get(TRANSFORMATION_DIMENSIONS)? {
        Value::Array(dimensions) => {
            let mut carried = Map::new();
            for dimension in dimensions {
                let key = dimension.get(DIMENSION_KEY).and_then(Value::as_str)?;
                let value = dimension
                    .get(DIMENSION_VALUE)
                    .and_then(Value::as_str)
                    .unwrap_or("");
                carried.insert(key.to_string(), Value::String(value.to_string()));
            }
            Some(Value::Object(carried))
        }
        Value::Object(dimensions) => Some(Value::Object(dimensions.clone())),
        _ => None,
    }
}

/// Whether the owning service reports the resource ready.
///
/// Nothing is asked, and nothing waits: a group EXISTS from the moment `CreateLogGroup`
/// answers — a stream can be made in it and events put to it — a stream from the moment
/// `CreateLogStream` answers, and a filter is in force the moment `PutMetricFilter` or
/// `PutSubscriptionFilter` answers. None of those calls reports a non-terminal state for the
/// resource to settle out of.
pub(super) fn ready() -> Readiness {
    Readiness::Ready
}

/// Whether the owning service has finished removing a deleted resource.
///
/// Nothing is asked: each of `DeleteLogGroup`, `DeleteLogStream`, `DeleteMetricFilter` and
/// `DeleteSubscriptionFilter` takes the resource away as it answers, and CloudWatch Logs
/// reports no state a removed one is still being deleted in.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Bring the tag set of a log group that ALREADY EXISTS into line with what the deployment now
/// asks for, through that service's own `TagResource` and `UntagResource`.
///
/// `CreateLogGroup`'s `tags` member applies to the group that call creates and to no group
/// that already exists, and none of the calls that change a group carries a tag — so this is
/// where the set a group is to end up carrying is reconciled: a stack that re-states its own
/// `Tags` differently, or one whose STACK-level tags moved, is a change to every resource it
/// propagates them to.
///
/// What those two calls take is a CALLER's tag set, and this service refuses the reserved
/// namespace on both of them ("Do not use the `aws:` prefix in your tag names or values") — so
/// the three records CloudFormation keeps about a resource it provisioned are neither sent nor
/// taken away here: they travelled with the create, they are the same three for every
/// deployment of the same logical resource of the same stack, and nothing a later deployment
/// asks for moves them.
///
/// Only the keys CLOUDFORMATION itself gave the group before this deployment may be taken away
/// (`applied_before`): a key put on the group through that service's own tagging call is
/// nobody's to remove here. The set in force is read from that service rather than from the
/// stack's record, so what the group ends up carrying is the declared set whatever else
/// touched it; a group that service no longer holds has no tag set to reconcile.
///
/// A stream, a metric filter and a subscription filter are not taggable at all, and CloudWatch
/// Logs tags no resource policy, so none of them has a tag set to bring into line.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &BTreeSet<String>,
) -> Result<(), Refusal> {
    if kind != Kind::LogGroup {
        return Ok(());
    }
    let arn = log_group_arn(region, &resource.physical_resource_id);
    let Some(held) = listed_tags(ctx, region, &arn).await? else {
        return Ok(());
    };
    let wanted = storable_tags(declared, propagated);
    let added: Vec<(String, String)> = wanted
        .iter()
        .filter(|(key, value)| !super::is_reserved_tag_key(key) && held.get(key) != Some(value))
        .cloned()
        .collect();
    let removed: Vec<String> = held
        .keys()
        .filter(|key| {
            !super::is_reserved_tag_key(key)
                && applied_before.contains(*key)
                && !wanted.iter().any(|(wanted, _)| wanted == *key)
        })
        .cloned()
        .collect();
    if !added.is_empty() {
        let request = serde_json::json!({
            "resourceArn": arn.clone(),
            "tags": added
                .into_iter()
                .map(|(key, value)| (key, Value::String(value)))
                .collect::<Map<String, Value>>(),
        });
        call_logs(ctx, region, kind, "TagResource", &request).await?;
    }
    if !removed.is_empty() {
        let request = serde_json::json!({
            "resourceArn": arn,
            "tagKeys": removed,
        });
        call_logs(ctx, region, kind, "UntagResource", &request).await?;
    }
    Ok(())
}

/// The ARN that service addresses one log group by on its tagging calls:
/// "`arn:aws:logs:Region:account-id:log-group:log-group-name`"
/// (`TagResource$resourceArn`), which is this emulator's own ARN for the resource.
fn log_group_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("logs", region, &format!("log-group:{name}"))
}

/// The tag set CloudWatch Logs holds for the resource `arn` names, read with its own
/// `ListTagsForResource` — "the list of tags associated with the requested resource" — or
/// `None` for a resource that service no longer holds, which has no tag set to reconcile.
async fn listed_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> Result<Option<BTreeMap<String, String>>, Refusal> {
    let request = serde_json::json!({"resourceArn": arn});
    let answer = match call_logs(ctx, region, Kind::LogGroup, "ListTagsForResource", &request).await
    {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(Some(
        answer
            .get("tags")
            .and_then(Value::as_object)
            .map(|tags| {
                tags.iter()
                    .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
    ))
}

/// Apply a CHANGED declaration to the resource the stack already has, through the owning
/// service's own calls.
///
/// A metric filter is `PutMetricFilter` again, the one call documented to create OR update
/// one, so the filter keeps its identity and the whole declaration is applied.
///
/// A log group's changeable configuration is the three settings CloudWatch Logs publishes a
/// call for ([`group_settings`]): a declaration that adds or re-values one applies it, and
/// one that no longer states it is applied with that service's own call for having none
/// (`DeleteRetentionPolicy`, `DeleteDataProtectionPolicy`, `DeleteIndexPolicy`). Its
/// `KmsKeyId` is the key the group's data is encrypted with, which that service changes with
/// `AssociateKmsKey`/`DisassociateKmsKey`.
///
/// A log group's `LogGroupClass` is REFUSED: "the value of `logGroupClass` can't be changed
/// after a log group is created", and no call of that service states it for a group that
/// exists, so a deployment that asks for one fails the resource and its ROLLBACK with it
/// ([`class_cannot_change`]) rather than reporting a success that dropped the caller's change.
///
/// `Ok(None)` is a change no call can make on a resource whose identity is what the declaration
/// moves: a stream's own NAME, which the deployment replaces the resource for instead.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    match kind {
        Kind::LogGroup => {
            refuse_unapplied_properties(declared, &resource.resource_type, LOG_GROUP_PROPERTIES)?;
            if declared_text(declared, LOG_GROUP_CLASS)
                != declared_text(&resource.properties, LOG_GROUP_CLASS)
            {
                return Err(class_cannot_change());
            }
            let name = resource.physical_resource_id.clone();
            update_log_group(ctx, region, &name, &resource.properties, declared).await?;
            Ok(Some(Created::attributes(BTreeMap::new())))
        }
        // A stream's own NAME is its identity, so a declaration that states another one
        // describes a different stream and the deployment replaces the resource itself. The
        // group that HOLDS the stream is the other half of its identity: a declaration
        // naming another group is applied by making the stream there and taking the old one
        // out of the group it was in.
        Kind::LogStream => {
            if moved_to_another_group(resource, declared) {
                return replace_in_another_group(ctx, region, kind, resource, declared)
                    .await
                    .map(Some);
            }
            Ok(None)
        }
        Kind::MetricFilter => {
            if moved_to_another_group(resource, declared) {
                return replace_in_another_group(ctx, region, kind, resource, declared)
                    .await
                    .map(Some);
            }
            put_metric_filter(ctx, region, resource, declared)
                .await
                .map(Some)
        }
        Kind::SubscriptionFilter => {
            if moved_to_another_group(resource, declared) {
                return replace_in_another_group(ctx, region, kind, resource, declared)
                    .await
                    .map(Some);
            }
            put_subscription_filter(ctx, region, resource, declared)
                .await
                .map(Some)
        }
        Kind::Transformer => {
            if transformer::group(declared)? != transformer::group(&resource.properties)? {
                return Ok(None);
            }
            transformer::put(ctx, region, resource, declared)
                .await
                .map(Some)
        }
        // An account-scoped policy's own NAME is its whole identity, so a declaration that
        // states another one describes a different policy and the deployment replaces the
        // resource itself; everything else the type states is the document, which
        // `PutResourcePolicy` replaces on the policy that exists.
        Kind::ResourcePolicy => put_resource_policy(ctx, region, resource, declared)
            .await
            .map(Some),
    }
}

/// The refusal of a declaration that states a log group's CLASS differently from the one the
/// group was created under.
///
/// "The value of `logGroupClass` can't be changed after a log group is created"
/// (`CreateLogGroup$logGroupClass`): that create is the one call of the owning service that
/// states the class at all, so there is no call to make for the change — nor for the change
/// BACK, which is what fails the rollback of such a deployment as well
/// ([`super::CREATE_ONLY_PROPERTY`] is the code that says so).
///
/// The provider refused the REQUEST itself rather than passing on an answer of that service, so
/// what it reports is its own exception for exactly that, stating the TYPE IT MANAGES
/// ([`refused_removal`] is the same wording for the removal this provider refuses) — nothing
/// here comes from any one deployment.
fn class_cannot_change() -> Refusal {
    provider_refusal(Kind::LogGroup, super::CREATE_ONLY_PROPERTY)
}

/// The refusal the provider of `kind` raises for a request IT refuses, under `code`.
///
/// A provider written against the resource-provider plugin re-raises such a request as that
/// plugin's invalid-request exception, stating what IT was doing — which, where no answer of the
/// owning service is being passed on, is the type it manages and nothing else
/// ([`super::invalid_request_exception`] with no sentence behind it).
fn provider_refusal(kind: Kind, code: &str) -> Refusal {
    super::invalid_request_exception(
        type_name(kind),
        Refusal {
            code: code.to_string(),
            message: String::new(),
        },
    )
}

/// Whether a declaration states a DIFFERENT log group from the one the record's resource
/// lives in, for one of the three types whose resource exists inside a group.
///
/// A declaration that states no group at all moves nothing: the create's own refusal
/// ([`missing`]) is what judges it.
fn moved_to_another_group(resource: &StoredResource, declared: &Value) -> bool {
    declared_log_group(declared)
        .is_some_and(|group| Some(group) != declared_log_group(&resource.properties))
}

/// Apply a declaration that moves a stream or a filter to ANOTHER log group, by REPLACING
/// the resource: the child is made in the group now declared, and the one it replaced is
/// taken out of the group it was in.
///
/// That order is CloudFormation's own for a replacement — the new resource is created and
/// the old one cleaned up afterwards — so a failure to make the new child leaves the old one
/// standing. What the removal answers changes nothing about the deployment, exactly as it
/// changes nothing for the cleanup `Delete` the algorithm itself owes a replaced resource
/// ([`super::reconcile`]): the replacement is already in force, and a child the owning
/// service could not take out of the group it was in is not a child this resource still
/// publishes. A child whose GROUP has already gone is in that position too, which is why the
/// removal is the same call [`delete`] makes and is judged the same way.
async fn replace_in_another_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let created = match kind {
        Kind::LogStream => create_log_stream(ctx, region, resource, declared).await?,
        Kind::MetricFilter => put_metric_filter(ctx, region, resource, declared).await?,
        Kind::SubscriptionFilter => {
            put_subscription_filter(ctx, region, resource, declared).await?
        }
        // A log group is not inside a group: it is the parent, and a renamed group is a
        // different resource the deployment replaces for itself. An account-scoped resource
        // policy is in no group at all, and is replaced the same way.
        Kind::LogGroup | Kind::ResourcePolicy | Kind::Transformer => {
            return Ok(Created::attributes(BTreeMap::new()))
        }
    };
    let _ = delete(ctx, region, kind, resource).await;
    Ok(created)
}

/// Apply the three settings of a log group that a deployment states differently, and the KMS
/// key it names differently, to the group `name`.
async fn update_log_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    before: &Value,
    after: &Value,
) -> Result<(), Refusal> {
    // Retention: put where the new declaration states one, deleted where it no longer does
    // ("Deletes the specified retention policy", which is what takes a group back to
    // retaining its events for ever).
    if after.get("RetentionInDays") != before.get("RetentionInDays") {
        match after.get("RetentionInDays") {
            Some(days) if !days.is_null() => {
                let days = retention_days(days).ok_or_else(|| Refusal {
                    code: MISSING_PROPERTY.to_string(),
                    message: format!(
                        "the RetentionInDays property of {LOGS_LOG_GROUP} is a number of \
                         days, and {days} is not one"
                    ),
                })?;
                let request = serde_json::json!({
                    "logGroupName": name,
                    "retentionInDays": days,
                });
                call_logs(ctx, region, Kind::LogGroup, "PutRetentionPolicy", &request).await?;
            }
            _ => {
                let request = serde_json::json!({"logGroupName": name});
                call_logs(
                    ctx,
                    region,
                    Kind::LogGroup,
                    "DeleteRetentionPolicy",
                    &request,
                )
                .await?;
            }
        }
    }
    if after.get("DataProtectionPolicy") != before.get("DataProtectionPolicy") {
        match after.get("DataProtectionPolicy") {
            Some(policy) if !policy.is_null() => {
                let request = serde_json::json!({
                    "logGroupIdentifier": name,
                    "policyDocument": policy_document(policy),
                });
                call_logs(
                    ctx,
                    region,
                    Kind::LogGroup,
                    "PutDataProtectionPolicy",
                    &request,
                )
                .await?;
            }
            _ => {
                let request = serde_json::json!({"logGroupIdentifier": name});
                call_logs(
                    ctx,
                    region,
                    Kind::LogGroup,
                    "DeleteDataProtectionPolicy",
                    &request,
                )
                .await?;
            }
        }
    }
    if after.get("FieldIndexPolicies") != before.get("FieldIndexPolicies") {
        let policies = field_index_policies(after);
        if policies.is_empty() {
            let request = serde_json::json!({"logGroupIdentifier": name});
            call_logs(ctx, region, Kind::LogGroup, "DeleteIndexPolicy", &request).await?;
        }
        for policy in policies {
            let request = serde_json::json!({
                "logGroupIdentifier": name,
                "policyDocument": policy_document(&policy),
            });
            call_logs(ctx, region, Kind::LogGroup, "PutIndexPolicy", &request).await?;
        }
    }
    // Deletion protection is turned on and off on the group that exists, through the call that
    // service publishes for exactly that: "enables or disables deletion protection for the
    // specified log group". A declaration that no longer states it asks for the default a group
    // is created with, which is protection disabled.
    let protected = |properties: &Value| {
        properties
            .get(DELETION_PROTECTION_ENABLED)
            .and_then(declared_flag)
            .unwrap_or(false)
    };
    if protected(after) != protected(before) {
        let request = serde_json::json!({
            "logGroupIdentifier": name,
            "deletionProtectionEnabled": protected(after),
        });
        call_logs(
            ctx,
            region,
            Kind::LogGroup,
            "PutLogGroupDeletionProtection",
            &request,
        )
        .await?;
    }
    let key_before = declared_text(before, "KmsKeyId");
    let key_after = declared_text(after, "KmsKeyId");
    if key_after != key_before {
        match key_after {
            Some(key) => {
                let request = serde_json::json!({
                    "logGroupName": name,
                    "kmsKeyId": key,
                });
                call_logs(ctx, region, Kind::LogGroup, "AssociateKmsKey", &request).await?;
            }
            None => {
                let request = serde_json::json!({"logGroupName": name});
                call_logs(ctx, region, Kind::LogGroup, "DisassociateKmsKey", &request).await?;
            }
        }
    }
    Ok(())
}

/// Delete the resource a stack created.
///
/// A group is `DeleteLogGroup` ("Deletes the specified log group and permanently deletes all
/// the archived log events associated with the log group"), a stream `DeleteLogStream`, a
/// metric filter `DeleteMetricFilter` and a subscription filter `DeleteSubscriptionFilter`,
/// each addressed by the name the create used. A resource the
/// owning service no longer holds is already in the state the delete asks for, judged on the
/// CODE and never on a message — which is also what makes deleting a stream or a filter
/// whose GROUP has already gone a completed deletion rather than a failure.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (operation, request) = match kind {
        Kind::LogGroup => (
            "DeleteLogGroup",
            serde_json::json!({"logGroupName": resource.physical_resource_id.clone()}),
        ),
        Kind::LogStream => (
            "DeleteLogStream",
            serde_json::json!({
                "logGroupName": required_log_group(resource)?,
                "logStreamName": resource.physical_resource_id.clone(),
            }),
        ),
        Kind::MetricFilter => (
            "DeleteMetricFilter",
            serde_json::json!({
                "logGroupName": required_log_group(resource)?,
                "filterName": resource.physical_resource_id.clone(),
            }),
        ),
        Kind::SubscriptionFilter => (
            "DeleteSubscriptionFilter",
            serde_json::json!({
                "logGroupName": required_log_group(resource)?,
                "filterName": resource.physical_resource_id.clone(),
            }),
        ),
        Kind::Transformer => (
            "DeleteTransformer",
            serde_json::json!({"logGroupIdentifier": transformer::group(&resource.properties)?}),
        ),
        // "Deletes a resource policy from this account": the policy a stack put is taken off
        // by the `policyName` it was put under, which is this resource's physical id.
        Kind::ResourcePolicy => (
            "DeleteResourcePolicy",
            serde_json::json!({"policyName": resource.physical_resource_id.clone()}),
        ),
    };
    match call_logs(ctx, region, kind, operation, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refused_removal(kind, refusal)),
    }
}

/// The refusal of a REMOVAL as the provider of `kind` reports it.
///
/// A log group's provider re-raises a refusal of the delete REQUEST as the resource-provider
/// plugin's invalid-request exception stating the TYPE IT MANAGES and nothing else
/// ([`super::invalid_request_exception`] with no sentence of the owning service behind it):
/// what a client is told is that the request to remove a resource of this type was not a valid
/// one, which is the whole of what that provider's delete path says. The group a deployment
/// cannot remove while deletion protection is on is exactly that case — "deletion protection
/// blocks all deletion operations until it is explicitly disabled", and that service refuses
/// the call as a parameter it cannot act on.
///
/// Every other kind reports the removal's refusal the way its other refusals are reported
/// ([`provider_exception`]), and so does a refusal of any class other than that one
/// exception's, which is a refusal the wording does not belong to.
fn refused_removal(kind: Kind, refusal: Refusal) -> Refusal {
    match kind {
        Kind::LogGroup => provider_refusal(kind, &refusal.code),
        Kind::Transformer => refusal,
        Kind::LogStream | Kind::MetricFilter | Kind::SubscriptionFilter | Kind::ResourcePolicy => {
            refusal
        }
    }
}

/// Delete one log group, for the create that has to take back the group it made.
async fn delete_log_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({"logGroupName": name});
    call_logs(ctx, region, Kind::LogGroup, "DeleteLogGroup", &request)
        .await
        .map(|_| ())
}

/// The resource's configuration as the owning service reports it, for drift detection.
///
/// A group is read with `DescribeLogGroups` filtered to its own name, a metric filter with
/// `DescribeMetricFilters` and a subscription filter with `DescribeSubscriptionFilters`, each
/// filtered to its own name and each answer mapped back onto the
/// property vocabulary the type declares. A STREAM reports nothing to compare: both of its
/// properties are its identity, so there is no configuration of it that could drift.
/// `None` is a resource the owning service no longer holds, which is a deleted one.
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let name = resource.physical_resource_id.clone();
    match kind {
        Kind::LogGroup => {
            let request = serde_json::json!({"logGroupNamePrefix": name.clone()});
            let answer =
                match call_logs(ctx, region, Kind::LogGroup, "DescribeLogGroups", &request).await {
                    Ok(answer) => answer,
                    Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
                    Err(refusal) => return Err(refusal),
                };
            let Some(group) =
                answer
                    .get("logGroups")
                    .and_then(Value::as_array)
                    .and_then(|groups| {
                        groups.iter().find(|group| {
                            group.get("logGroupName").and_then(Value::as_str) == Some(name.as_str())
                        })
                    })
            else {
                return Ok(None);
            };
            let mut configuration = Map::new();
            for (property, member) in [
                ("LogGroupName", "logGroupName"),
                ("KmsKeyId", "kmsKeyId"),
                (LOG_GROUP_CLASS, "logGroupClass"),
                (DELETION_PROTECTION_ENABLED, "deletionProtectionEnabled"),
                ("RetentionInDays", "retentionInDays"),
            ] {
                if let Some(value) = group.get(member) {
                    configuration.insert(property.to_string(), value.clone());
                }
            }
            Ok(Some(Value::Object(configuration)))
        }
        Kind::Transformer => transformer::actual(ctx, region, resource).await,
        Kind::LogStream => Ok(None),
        Kind::MetricFilter => {
            let request = serde_json::json!({
                "logGroupName": required_log_group(resource)?,
                "filterNamePrefix": name.clone(),
            });
            let answer = match call_logs(
                ctx,
                region,
                Kind::MetricFilter,
                "DescribeMetricFilters",
                &request,
            )
            .await
            {
                Ok(answer) => answer,
                Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
                Err(refusal) => return Err(refusal),
            };
            let Some(filter) = answer
                .get("metricFilters")
                .and_then(Value::as_array)
                .and_then(|filters| {
                    filters.iter().find(|filter| {
                        filter.get("filterName").and_then(Value::as_str) == Some(name.as_str())
                    })
                })
            else {
                return Ok(None);
            };
            let mut configuration = Map::new();
            for (property, member) in [
                ("FilterName", "filterName"),
                ("FilterPattern", "filterPattern"),
                ("LogGroupName", "logGroupName"),
            ] {
                if let Some(value) = filter.get(member) {
                    configuration.insert(property.to_string(), value.clone());
                }
            }
            Ok(Some(Value::Object(configuration)))
        }
        Kind::SubscriptionFilter => {
            let request = serde_json::json!({
                "logGroupName": required_log_group(resource)?,
                "filterNamePrefix": name.clone(),
            });
            let answer = match call_logs(
                ctx,
                region,
                Kind::SubscriptionFilter,
                "DescribeSubscriptionFilters",
                &request,
            )
            .await
            {
                Ok(answer) => answer,
                Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
                Err(refusal) => return Err(refusal),
            };
            let Some(filter) = answer
                .get("subscriptionFilters")
                .and_then(Value::as_array)
                .and_then(|filters| {
                    filters.iter().find(|filter| {
                        filter.get("filterName").and_then(Value::as_str) == Some(name.as_str())
                    })
                })
            else {
                return Ok(None);
            };
            let mut configuration = Map::new();
            for (property, member) in [
                ("ApplyOnTransformedLogs", "applyOnTransformedLogs"),
                ("DestinationArn", "destinationArn"),
                ("Distribution", "distribution"),
                ("FilterName", "filterName"),
                ("FilterPattern", "filterPattern"),
                ("LogGroupName", "logGroupName"),
                ("RoleArn", "roleArn"),
            ] {
                if let Some(value) = filter.get(member) {
                    configuration.insert(property.to_string(), value.clone());
                }
            }
            Ok(Some(Value::Object(configuration)))
        }
        // `DescribeResourcePolicies` reports the account's policies — the scope it defaults
        // to for a request that names no resource — so the policy a stack put is the entry
        // under its own name. The document is reported as the JSON it parses as, which is
        // the form a template declares it in, and as the text it came in otherwise. A policy
        // that service no longer holds reports nothing, which is a deleted one.
        Kind::ResourcePolicy => {
            let answer = match call_logs(
                ctx,
                region,
                Kind::ResourcePolicy,
                "DescribeResourcePolicies",
                &serde_json::json!({}),
            )
            .await
            {
                Ok(answer) => answer,
                Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
                Err(refusal) => return Err(refusal),
            };
            let Some(policy) = answer
                .get("resourcePolicies")
                .and_then(Value::as_array)
                .and_then(|policies| {
                    policies.iter().find(|policy| {
                        policy.get("policyName").and_then(Value::as_str) == Some(name.as_str())
                    })
                })
            else {
                return Ok(None);
            };
            let mut configuration = Map::new();
            configuration.insert(POLICY_NAME.to_string(), Value::String(name.clone()));
            if let Some(document) = policy.get("policyDocument").and_then(Value::as_str) {
                configuration.insert(
                    POLICY_DOCUMENT.to_string(),
                    serde_json::from_str::<Value>(document)
                        .unwrap_or_else(|_| Value::String(document.to_string())),
                );
            }
            Ok(Some(Value::Object(configuration)))
        }
    }
}

/// The group a stream or a filter belongs to, read off the record.
///
/// `LogGroupName` is a required property of both types, so a declaration carrying none
/// describes no resource that could be created: it is refused here, naming that property,
/// rather than sent as a request the owning service would reject.
fn required_log_group(resource: &StoredResource) -> Result<String, Refusal> {
    declared_log_group(&resource.properties).ok_or_else(|| missing(resource, LOG_GROUP_NAME))
}

/// The `LogGroupName` one declaration states, if it states one at all.
fn declared_log_group(properties: &Value) -> Option<String> {
    declared_text(properties, LOG_GROUP_NAME)
}

/// The refusal for a declaration that states none of a property its type requires.
fn missing(resource: &StoredResource, property: &str) -> Refusal {
    Refusal {
        code: MISSING_PROPERTY.to_string(),
        message: format!("{} declares no {property}", resource.resource_type),
    }
}

/// One declared property as the text the request carries, or `None` where the declaration
/// states no value for it. A value that is not a string is carried as the text it is, since
/// each of these members is a string on the wire.
fn declared_text(properties: &Value, property: &str) -> Option<String> {
    match properties.get(property)? {
        Value::Null => None,
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A declared boolean in either spelling a template gives one: JSON's boolean, or the text a
/// template spells one as, read case-insensitively. `None` is a value that is no boolean at
/// all, which the owning service's own validation is what judges.
fn declared_flag(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) if text.eq_ignore_ascii_case("true") => Some(true),
        Value::String(text) if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

/// A declared number in either spelling a template gives one, for the one transformation
/// member the API models as a double.
fn declared_number(value: &Value) -> Option<Value> {
    match value {
        Value::Number(_) => Some(value.clone()),
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        _ => None,
    }
}

/// The refusal for a declared property no call this module makes carries, naming which
/// property it was: refusing is what keeps a resource from being reported as created — or as
/// updated — with less than its declaration asked for. `properties` is the document the
/// deployment DECLARES, which on an update is not the one the record carries.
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

/// The type `kind` names, as a template declares it — the inverse of [`kind_of`], and the
/// type one of these providers names as the type it manages ([`provider_exception`]).
fn type_name(kind: Kind) -> &'static str {
    match kind {
        Kind::LogGroup => LOGS_LOG_GROUP,
        Kind::LogStream => LOGS_LOG_STREAM,
        Kind::MetricFilter => LOGS_METRIC_FILTER,
        Kind::SubscriptionFilter => LOGS_SUBSCRIPTION_FILTER,
        Kind::ResourcePolicy => LOGS_RESOURCE_POLICY,
        Kind::Transformer => LOGS_TRANSFORMER,
    }
}

/// One refusal Amazon CloudWatch Logs answered, as the EXCEPTION the provider of `kind`
/// raises for it — which is what CloudFormation quotes on the failed resource's event
/// ([`super::handler_failure_reason`]).
///
/// A provider written against the CloudFormation resource-provider plugin re-raises a refusal
/// of the REQUEST as that plugin's invalid-request exception
/// ([`super::invalid_request_exception`]) with the TYPE the handler manages as its label: its
/// wording carries that type and the SDK exception it wrapped — that service's own sentence
/// plus its SDK's diagnostic of the call ([`super::sdk_message`]) — so the reason reads
/// `Invalid request provided: AWS::Logs::MetricFilter. <the SDK exception>`. A provider that
/// passes the refusal on reports that SDK exception alone, with none of the plugin's wording
/// around it ([`words_the_plugin_exception`]).
///
/// A refusal of any OTHER class is passed on as that service worded it whichever provider
/// answered: a group whose name is already taken, or a group a declaration names that is not
/// there, reaches the event as that service's sentence alone.
fn provider_exception(kind: Kind, refusal: Refusal) -> Refusal {
    if !words_the_plugin_exception(kind) {
        return refusal;
    }
    super::invalid_request_exception(&format!("{}. ", type_name(kind)), refusal)
}

/// Whether the provider of `kind` words a refused request in the resource-provider plugin's
/// own invalid-request exception, naming the type it manages, rather than passing the owning
/// service's exception on as it came.
///
/// Which of the two a type is, is that type's provider's: it cannot be derived from the
/// service, since one service's types are deployed by providers written independently of each
/// other, and the same question is answered per type across this crate
/// ([`crate::state::provisioner::Provisioner::handler_message`]). Only a recorded
/// `ResourceStatusReason` settles it, and the recordings of these types' failures disagree:
/// the FILTER types' reasons carry the plugin's wording around the type they manage, while the
/// LOG GROUP's reason for a declared retention outside the set that service admits carries that
/// service's own sentence and its SDK's diagnostic alone (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, the nested-stack platform checks of
/// `cloudformation__cloudwatch__ecr__ecs__elbv2__logs`, whose child's reason reads `Resource
/// handler returned message: "<that service's retention sentence> (Service: CloudWatchLogs,
/// Status Code: 400, Request ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
fn words_the_plugin_exception(kind: Kind) -> bool {
    match kind {
        Kind::LogGroup | Kind::Transformer => false,
        Kind::LogStream | Kind::MetricFilter | Kind::SubscriptionFilter | Kind::ResourcePolicy => {
            true
        }
    }
}

/// Call one Amazon CloudWatch Logs operation on the awsJson1_1 wire its model declares.
///
/// `kind` is the type whose provider is making the call, because a refusal that service
/// answers is reported as the exception THAT provider raises for it
/// ([`provider_exception`]).
async fn call_logs(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        LOGS_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{LOGS_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
    .map_err(|refusal| provider_exception(kind, refusal))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six type names this module owns are exactly the ones it claims, and nothing
    /// else: a near miss of one is another type's, which this module must not answer for.
    #[test]
    fn the_owned_types_are_the_six_logs_types() {
        let cases: &[(&str, Option<Kind>)] = &[
            (LOGS_LOG_GROUP, Some(Kind::LogGroup)),
            (LOGS_LOG_STREAM, Some(Kind::LogStream)),
            (LOGS_METRIC_FILTER, Some(Kind::MetricFilter)),
            (LOGS_SUBSCRIPTION_FILTER, Some(Kind::SubscriptionFilter)),
            (LOGS_RESOURCE_POLICY, Some(Kind::ResourcePolicy)),
            (LOGS_TRANSFORMER, Some(Kind::Transformer)),
            ("AWS::Logs::LogGroupAlias", None),
            ("AWS::SQS::Queue", None),
            ("", None),
        ];
        for (resource_type, expected) in cases {
            let actual = kind_of(resource_type);
            assert_eq!(
                actual, *expected,
                "case {resource_type:?}: expected kind_of {expected:?}, got {actual:?}"
            );
        }
    }

    /// Each kind names the type whose provider makes its calls, and that name resolves back to
    /// the same kind: the exception a refused call is reported as names the type from here
    /// ([`provider_exception`]), so a kind mapped to another type's name would report the wrong
    /// type on a failed resource of every kind this module owns.
    #[test]
    fn each_kind_names_the_type_it_provisions() {
        let cases: &[(Kind, &str)] = &[
            (Kind::LogGroup, LOGS_LOG_GROUP),
            (Kind::LogStream, LOGS_LOG_STREAM),
            (Kind::MetricFilter, LOGS_METRIC_FILTER),
            (Kind::SubscriptionFilter, LOGS_SUBSCRIPTION_FILTER),
            (Kind::ResourcePolicy, LOGS_RESOURCE_POLICY),
            (Kind::Transformer, LOGS_TRANSFORMER),
        ];
        for (kind, expected) in cases {
            let named = type_name(*kind);
            assert_eq!(
                named, *expected,
                "case {kind:?}: expected the type name {expected:?}, got {named:?}"
            );
            let round_tripped = kind_of(named);
            assert_eq!(
                round_tripped,
                Some(*kind),
                "case {kind:?}: expected {named:?} to name this kind again, got \
                 {round_tripped:?}"
            );
        }
    }

    /// A transformation's members reach `PutMetricFilter` under that call's own names, with
    /// the template's `[{Key, Value}]` dimensions as the MAP the API takes — and a member the
    /// declaration leaves out is left out of the request rather than sent empty.
    #[test]
    fn a_transformation_is_carried_under_the_api_member_names() {
        let declared = serde_json::json!({
            "MetricTransformations": [{
                "MetricName": "Errors",
                "MetricNamespace": "Service/Logs",
                "MetricValue": "1",
                "DefaultValue": 0,
                "Unit": "Count",
                "Dimensions": [{"Key": "Stage", "Value": "$.stage"}]
            }]
        });
        let carried = metric_transformations(&declared);
        let expected = serde_json::json!([{
            "metricName": "Errors",
            "metricNamespace": "Service/Logs",
            "metricValue": "1",
            "defaultValue": 0,
            "unit": "Count",
            "dimensions": {"Stage": "$.stage"}
        }]);
        assert_eq!(
            carried, expected,
            "case \"a full transformation\": expected {expected}, got {carried}"
        );

        let sparse = serde_json::json!({
            "MetricTransformations": [{
                "MetricName": "Hits",
                "MetricNamespace": "Service/Logs",
                "MetricValue": "1"
            }]
        });
        let carried = metric_transformations(&sparse);
        let expected = serde_json::json!([{
            "metricName": "Hits",
            "metricNamespace": "Service/Logs",
            "metricValue": "1"
        }]);
        assert_eq!(
            carried, expected,
            "case \"only the required members\": expected {expected}, got {carried}"
        );
    }

    /// A retention a template writes as text is the same number of days as one written as a
    /// JSON number, and a value that is no number of days at all is none.
    #[test]
    fn a_retention_is_read_in_either_spelling() {
        let cases: &[(&str, Value, Option<i64>)] = &[
            ("a JSON number", serde_json::json!(14), Some(14)),
            ("the text of one", serde_json::json!("14"), Some(14)),
            ("text with spaces", serde_json::json!(" 30 "), Some(30)),
            ("a word", serde_json::json!("forever"), None),
            ("a boolean", serde_json::json!(true), None),
        ];
        for (case, value, expected) in cases {
            let actual = retention_days(value);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected retention_days {expected:?}, got {actual:?}"
            );
        }
    }

    /// A policy property reaches its call as TEXT whichever way the template wrote it: the
    /// document as an object, or the text of one.
    #[test]
    fn a_policy_reaches_its_call_as_text() {
        let object = serde_json::json!({"Name": "a-policy", "Version": "2021-06-01"});
        let as_text = policy_document(&object);
        assert_eq!(
            as_text, r#"{"Name":"a-policy","Version":"2021-06-01"}"#,
            "case \"an object\": expected the document as text, got {as_text:?}"
        );
        let written = Value::String("{\"Name\":\"a-policy\"}".to_string());
        let as_text = policy_document(&written);
        assert_eq!(
            as_text, "{\"Name\":\"a-policy\"}",
            "case \"text\": expected the text as written, got {as_text:?}"
        );
    }

    /// A property no call this module makes carries is refused, naming it, so nothing is
    /// reported created with less than the declaration asked for — and every property each
    /// type publishes is accepted.
    #[test]
    fn an_unapplied_property_is_refused() {
        let declared = serde_json::json!({
            "LogGroupName": "a-group",
            "RetentionInDays": 7,
            "KmsKeyId": "a-key",
            "LogGroupClass": "STANDARD",
            "DataProtectionPolicy": {},
            "FieldIndexPolicies": [],
            "Tags": []
        });
        assert!(
            refuse_unapplied_properties(&declared, LOGS_LOG_GROUP, LOG_GROUP_PROPERTIES).is_ok(),
            "case \"every published property\": expected it to be applied, got a refusal"
        );
        let unknown = serde_json::json!({"LogGroupName": "a-group", "Transformer": {}});
        let refusal = refuse_unapplied_properties(&unknown, LOGS_LOG_GROUP, LOG_GROUP_PROPERTIES)
            .expect_err("case \"a property no call carries\": expected a refusal");
        assert!(
            refusal.message.contains("Transformer"),
            "case \"a property no call carries\": expected the refusal to name it, got \
             {:?}",
            refusal.message
        );
    }
}
