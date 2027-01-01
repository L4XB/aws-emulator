// SPDX-License-Identifier: CC0-1.0

//! Whether a resource definition MATCHES the resource type's CloudFormation schema.
//!
//! `StartResourceEvaluation` evaluates a `ResourceDetails$ResourceConfiguration` "as per the
//! resource configuration schema type", and the only published schema type is a
//! CloudFormation resource schema ([`super::RESOURCE_CONFIGURATION_SCHEMA_TYPE_CFN`]). Such a
//! schema states, for every property of the type, the JSON TYPE that property's value has —
//! `MaxSessionDuration` is a number, a tag list is an array, a flag is a boolean — so a
//! definition carrying a value of another JSON type under a property is not an instance of the
//! type's schema at all, and there is no resource of the type for the proactive rules to be run
//! against. Config decides that before it starts an execution: it refuses the request as an
//! invalid parameter value and persists nothing, so nothing is listed under the evaluation
//! context the refused request named.
//!
//! A schema states two things about a document, and both are asked here:
//!
//! * WHICH properties the type has at all — a schema's `properties` are the complete set of
//!   members a definition of that type may carry, so a definition carrying a member the schema
//!   states no property for (a field of the owning service's own describe answer, say) is no
//!   instance of the type either; and
//! * the JSON TYPE of each of those properties' values.
//!
//! What is judged of a value is its JSON type, never its contents: whether the string under a
//! name property names an existing resource, whether a number sits inside a published range and
//! whether an object carries the members its own property type declares are questions about a
//! resource of the type, not about whether the document is one.
//!
//! ## The catalogue
//!
//! [`RESOURCE_SCHEMA_PROPERTIES`] is one row per resource type whose schema this emulator
//! records, each listing that type's properties with the JSON type the type's schema states for
//! it, read off the *AWS resource and property types reference* entry for that type (each
//! group below names it). It is deliberately a set of rows rather than a schema language: the
//! question this stage answers is "is this value of the type the property's schema states", and
//! a row answers exactly that.
//!
//! The catalogue is OPEN, the way this workspace's other reading of a resource type's contract
//! is (`cloudformation`'s pre-deployment property validation): a property no row covers and a
//! resource type with no rows at all are not judged here, because what such a property's schema
//! states is not recorded and a guess would refuse a definition the service accepts. Adding a
//! type is adding its rows.
//!
//! Which members a type HAS is decidable only from a row that lists the type's property set in
//! FULL, so each row says whether it does ([`ResourceSchemaProperties::states_every_property`]).
//! A row has to be complete to be safe there — a property the schema states but the row omits
//! would refuse a definition the real service accepts — so the complete rows are the types whose
//! schemas state few enough properties to carry in full, and the rest carry the properties whose
//! JSON type is recorded and leave the membership question unanswered.
//!
//! A property carrying JSON `null` carries no value, so there is nothing to judge under it; a
//! member the schema states no property for is judged by its NAME, whatever it carries.

use ::serde_json::Value;

/// The JSON type a CloudFormation resource schema states for a property's value, over the
/// types a property reference distinguishes.
///
/// `Integer` and `Number` are separate because the schema distinguishes them ("Type: Integer"
/// against "Type: Number"/"Type: Double"), and a whole number is a number: every value an
/// integer property admits a number property admits too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyType {
    /// "Type: Boolean".
    Boolean,
    /// "Type: Integer" / "Type: Long".
    Integer,
    /// "Type: Number" / "Type: Double".
    Number,
    /// "Type: String".
    String,
    /// "Type: Array of …".
    Array,
    /// "Type: Object", or a property type's own structure.
    Object,
}

impl PropertyType {
    /// Whether `value` is a value of this JSON type.
    ///
    /// A fraction is no value of an integer property, and a whole number IS one of a number
    /// property: a schema's `integer` admits exactly the numbers with no fractional part.
    pub fn admits(self, value: &Value) -> bool {
        match self {
            Self::Boolean => value.is_boolean(),
            Self::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
            Self::Number => value.is_number(),
            Self::String => value.is_string(),
            Self::Array => value.is_array(),
            Self::Object => value.is_object(),
        }
    }
}

/// The properties of one resource type whose JSON type its CloudFormation schema states, and
/// the type stated for each. See [`RESOURCE_SCHEMA_PROPERTIES`].
pub struct ResourceSchemaProperties {
    /// The resource type the rows below are the schema of, spelled as
    /// `ResourceDetails$ResourceType` carries it.
    pub resource_type: &'static str,
    /// Whether [`Self::properties`] is the WHOLE property set the type's schema states, so a
    /// member outside it is a member the type does not have. `false` where the row carries the
    /// properties whose JSON type is recorded and the type states more besides: then a member
    /// outside the row is not known to be undeclared and is left unjudged.
    pub states_every_property: bool,
    /// One entry per property the type's schema declares a JSON type for.
    pub properties: &'static [(&'static str, PropertyType)],
}

/// The resource schemas this emulator records, as the module docs describe: one entry per
/// resource type, listing its properties with the JSON type the *AWS resource and property
/// types reference* states for each.
pub const RESOURCE_SCHEMA_PROPERTIES: &[ResourceSchemaProperties] = &[
    // AWS::EC2::Subnet — "AWS::EC2::Subnet" in the resource and property types reference,
    // whose Properties and Return values sections together are the rows below: the type's
    // whole property set.
    ResourceSchemaProperties {
        resource_type: "AWS::EC2::Subnet",
        states_every_property: true,
        properties: &[
            ("AssignIpv6AddressOnCreation", PropertyType::Boolean),
            ("AvailabilityZone", PropertyType::String),
            ("AvailabilityZoneId", PropertyType::String),
            ("CidrBlock", PropertyType::String),
            ("EnableDns64", PropertyType::Boolean),
            ("EnableLniAtDeviceIndex", PropertyType::Integer),
            ("Ipv4IpamPoolId", PropertyType::String),
            ("Ipv4NetmaskLength", PropertyType::Integer),
            ("Ipv6CidrBlock", PropertyType::String),
            ("Ipv6CidrBlocks", PropertyType::Array),
            ("Ipv6IpamPoolId", PropertyType::String),
            ("Ipv6NetmaskLength", PropertyType::Integer),
            ("Ipv6Native", PropertyType::Boolean),
            ("MapPublicIpOnLaunch", PropertyType::Boolean),
            ("NetworkAclAssociationId", PropertyType::String),
            ("OutpostArn", PropertyType::String),
            ("PrivateDnsNameOptionsOnLaunch", PropertyType::Object),
            ("SubnetId", PropertyType::String),
            ("Tags", PropertyType::Array),
            ("VpcId", PropertyType::String),
        ],
    },
    // AWS::EC2::VPC — "AWS::EC2::VPC" in the resource and property types reference, whose
    // Properties and Return values sections together are the rows below: the type's whole
    // property set.
    ResourceSchemaProperties {
        resource_type: "AWS::EC2::VPC",
        states_every_property: true,
        properties: &[
            ("CidrBlock", PropertyType::String),
            ("CidrBlockAssociations", PropertyType::Array),
            ("DefaultNetworkAcl", PropertyType::String),
            ("DefaultSecurityGroup", PropertyType::String),
            ("EnableDnsHostnames", PropertyType::Boolean),
            ("EnableDnsSupport", PropertyType::Boolean),
            ("InstanceTenancy", PropertyType::String),
            ("Ipv4IpamPoolId", PropertyType::String),
            ("Ipv4NetmaskLength", PropertyType::Integer),
            ("Ipv6CidrBlocks", PropertyType::Array),
            ("Tags", PropertyType::Array),
            ("VpcId", PropertyType::String),
        ],
    },
    // AWS::EC2::SecurityGroup — "AWS::EC2::SecurityGroup" in the resource and property types
    // reference, whose Properties and Return values sections together are the rows below (the
    // return values are the group's `GroupId` and the `Id` of the same group): the type's whole
    // property set.
    ResourceSchemaProperties {
        resource_type: "AWS::EC2::SecurityGroup",
        states_every_property: true,
        properties: &[
            ("GroupDescription", PropertyType::String),
            ("GroupId", PropertyType::String),
            ("GroupName", PropertyType::String),
            ("Id", PropertyType::String),
            ("SecurityGroupEgress", PropertyType::Array),
            ("SecurityGroupIngress", PropertyType::Array),
            ("Tags", PropertyType::Array),
            ("VpcId", PropertyType::String),
        ],
    },
    // AWS::EC2::Volume — "AWS::EC2::Volume" in the resource and property types reference, whose
    // Properties and Return values sections together are the rows below: the type's whole
    // property set.
    ResourceSchemaProperties {
        resource_type: "AWS::EC2::Volume",
        states_every_property: true,
        properties: &[
            ("AutoEnableIO", PropertyType::Boolean),
            ("AvailabilityZone", PropertyType::String),
            ("Encrypted", PropertyType::Boolean),
            ("Iops", PropertyType::Integer),
            ("KmsKeyId", PropertyType::String),
            ("MultiAttachEnabled", PropertyType::Boolean),
            ("OutpostArn", PropertyType::String),
            ("Size", PropertyType::Integer),
            ("SnapshotId", PropertyType::String),
            ("Tags", PropertyType::Array),
            ("Throughput", PropertyType::Integer),
            ("VolumeId", PropertyType::String),
            ("VolumeType", PropertyType::String),
        ],
    },
    // AWS::S3::Bucket — "AWS::S3::Bucket" in the resource and property types reference. The
    // type states more properties than the rows below (one per further configuration a bucket
    // carries), so these are the ones whose JSON type is recorded.
    ResourceSchemaProperties {
        resource_type: "AWS::S3::Bucket",
        states_every_property: false,
        properties: &[
            ("AccessControl", PropertyType::String),
            ("Arn", PropertyType::String),
            ("BucketEncryption", PropertyType::Object),
            ("BucketName", PropertyType::String),
            ("CorsConfiguration", PropertyType::Object),
            ("DomainName", PropertyType::String),
            ("LifecycleConfiguration", PropertyType::Object),
            ("LoggingConfiguration", PropertyType::Object),
            ("NotificationConfiguration", PropertyType::Object),
            ("ObjectLockEnabled", PropertyType::Boolean),
            ("OwnershipControls", PropertyType::Object),
            ("PublicAccessBlockConfiguration", PropertyType::Object),
            ("Tags", PropertyType::Array),
            ("VersioningConfiguration", PropertyType::Object),
            ("WebsiteConfiguration", PropertyType::Object),
        ],
    },
    // AWS::DynamoDB::Table — "AWS::DynamoDB::Table" in the resource and property types
    // reference. The type states more properties than the rows below, so these are the ones
    // whose JSON type is recorded.
    ResourceSchemaProperties {
        resource_type: "AWS::DynamoDB::Table",
        states_every_property: false,
        properties: &[
            ("Arn", PropertyType::String),
            ("AttributeDefinitions", PropertyType::Array),
            ("BillingMode", PropertyType::String),
            ("DeletionProtectionEnabled", PropertyType::Boolean),
            ("GlobalSecondaryIndexes", PropertyType::Array),
            ("KeySchema", PropertyType::Array),
            ("LocalSecondaryIndexes", PropertyType::Array),
            ("PointInTimeRecoverySpecification", PropertyType::Object),
            ("ProvisionedThroughput", PropertyType::Object),
            ("SSESpecification", PropertyType::Object),
            ("StreamSpecification", PropertyType::Object),
            ("TableClass", PropertyType::String),
            ("TableName", PropertyType::String),
            ("Tags", PropertyType::Array),
            ("TimeToLiveSpecification", PropertyType::Object),
        ],
    },
    // AWS::IAM::Role — "AWS::IAM::Role" in the resource and property types reference. The type
    // states more properties than the rows below (the role's trust policy among them), so these
    // are the ones whose JSON type is recorded.
    ResourceSchemaProperties {
        resource_type: "AWS::IAM::Role",
        states_every_property: false,
        properties: &[
            ("Arn", PropertyType::String),
            ("Description", PropertyType::String),
            ("ManagedPolicyArns", PropertyType::Array),
            ("MaxSessionDuration", PropertyType::Integer),
            ("Path", PropertyType::String),
            ("PermissionsBoundary", PropertyType::String),
            ("Policies", PropertyType::Array),
            ("RoleId", PropertyType::String),
            ("RoleName", PropertyType::String),
            ("Tags", PropertyType::Array),
        ],
    },
    // AWS::Lambda::Function — "AWS::Lambda::Function" in the resource and property types
    // reference. The type states more properties than the rows below, so these are the ones
    // whose JSON type is recorded.
    ResourceSchemaProperties {
        resource_type: "AWS::Lambda::Function",
        states_every_property: false,
        properties: &[
            ("Architectures", PropertyType::Array),
            ("Arn", PropertyType::String),
            ("Code", PropertyType::Object),
            ("Description", PropertyType::String),
            ("Environment", PropertyType::Object),
            ("FunctionName", PropertyType::String),
            ("Handler", PropertyType::String),
            ("Layers", PropertyType::Array),
            ("MemorySize", PropertyType::Integer),
            ("PackageType", PropertyType::String),
            ("ReservedConcurrentExecutions", PropertyType::Integer),
            ("Role", PropertyType::String),
            ("Runtime", PropertyType::String),
            ("Tags", PropertyType::Array),
            ("Timeout", PropertyType::Integer),
            ("TracingConfig", PropertyType::Object),
            ("VpcConfig", PropertyType::Object),
        ],
    },
    // AWS::SQS::Queue — "AWS::SQS::Queue" in the resource and property types reference, whose
    // Properties and Return values sections together are the rows below — the queue's name and
    // every settable attribute of it bar the access policy, which types of its own carry, plus
    // the tags and the read-only ARN and URL: the type's whole property set, the same one this
    // workspace's pre-deployment validation of the type records.
    ResourceSchemaProperties {
        resource_type: "AWS::SQS::Queue",
        states_every_property: true,
        properties: &[
            ("Arn", PropertyType::String),
            ("ContentBasedDeduplication", PropertyType::Boolean),
            ("DeduplicationScope", PropertyType::String),
            ("DelaySeconds", PropertyType::Integer),
            ("FifoQueue", PropertyType::Boolean),
            ("FifoThroughputLimit", PropertyType::String),
            ("KmsDataKeyReusePeriodSeconds", PropertyType::Integer),
            ("KmsMasterKeyId", PropertyType::String),
            ("MaximumMessageSize", PropertyType::Integer),
            ("MessageRetentionPeriod", PropertyType::Integer),
            ("QueueName", PropertyType::String),
            ("QueueUrl", PropertyType::String),
            ("ReceiveMessageWaitTimeSeconds", PropertyType::Integer),
            ("RedriveAllowPolicy", PropertyType::Object),
            ("RedrivePolicy", PropertyType::Object),
            ("SqsManagedSseEnabled", PropertyType::Boolean),
            ("Tags", PropertyType::Array),
            ("VisibilityTimeout", PropertyType::Integer),
        ],
    },
    // AWS::SNS::Topic — "AWS::SNS::Topic" in the resource and property types reference. The
    // type states more properties than the rows below (the delivery and archive policies among
    // them), so these are the ones whose JSON type is recorded.
    ResourceSchemaProperties {
        resource_type: "AWS::SNS::Topic",
        states_every_property: false,
        properties: &[
            ("ContentBasedDeduplication", PropertyType::Boolean),
            ("DisplayName", PropertyType::String),
            ("FifoTopic", PropertyType::Boolean),
            ("KmsMasterKeyId", PropertyType::String),
            ("Subscription", PropertyType::Array),
            ("Tags", PropertyType::Array),
            ("TopicArn", PropertyType::String),
            ("TopicName", PropertyType::String),
        ],
    },
];

/// The catalogue's row for `resource_type`; `None` for a type it holds no schema for.
pub fn schema_row(resource_type: &str) -> Option<&'static ResourceSchemaProperties> {
    RESOURCE_SCHEMA_PROPERTIES
        .iter()
        .find(|schema| schema.resource_type == resource_type)
}

/// The properties of `resource_type` whose JSON type this emulator records, in the order the
/// catalogue states them; empty for a type it holds no schema for.
pub fn schema_of(resource_type: &str) -> &'static [(&'static str, PropertyType)] {
    schema_row(resource_type).map_or(&[], |schema| schema.properties)
}

/// The first property of `configuration` whose value is of another JSON type than the schema of
/// `resource_type` states for it, with the type that schema states; `None` when the definition
/// is an instance of the schema as far as this emulator records it — for a type with no rows,
/// for a property with none, for a property the definition does not carry or carries as `null`,
/// and for every value of the stated type.
///
/// The catalogue's order decides which mismatch is reported, so one definition is always
/// refused for the same property however its JSON members happen to be ordered.
pub fn property_of_another_type<'a>(
    resource_type: &str,
    configuration: &'a Value,
) -> Option<(&'static str, PropertyType, &'a Value)> {
    schema_of(resource_type)
        .iter()
        .find_map(|(property, declared)| {
            let value = configuration.get(property)?;
            // A property carrying no value has no JSON type to hold to its schema.
            if value.is_null() || declared.admits(value) {
                return None;
            }
            Some((*property, *declared, value))
        })
}

/// The first member of `configuration` the schema of `resource_type` states no property for,
/// for a type whose whole property set this emulator records
/// ([`ResourceSchemaProperties::states_every_property`]); `None` for a type with no such row and
/// for a definition every member of which the schema states.
///
/// A member is judged by its NAME — it is a member the type does not have, whatever it carries —
/// and the members are read in the document's own order.
pub fn property_the_schema_does_not_state<'a>(
    resource_type: &str,
    configuration: &'a Value,
) -> Option<&'a str> {
    let schema = schema_row(resource_type).filter(|schema| schema.states_every_property)?;
    configuration
        .as_object()?
        .keys()
        .find(|member| {
            !schema
                .properties
                .iter()
                .any(|(property, _)| property == member)
        })
        .map(String::as_str)
}

/// Why a resource definition is no instance of the CloudFormation schema of the resource type it
/// was submitted for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SchemaMismatch<'a> {
    /// A member the type's schema states no property for, as
    /// [`property_the_schema_does_not_state`] reads it.
    MemberOutsideTheSchema(&'a str),
    /// A property carrying a value of another JSON type than the schema states for it, as
    /// [`property_of_another_type`] reads it.
    PropertyOfAnotherType(&'static str, PropertyType, &'a Value),
}

/// Whether `configuration` is an instance of the schema of `resource_type`, as far as this
/// emulator records that schema: `Some` with what makes it none, `None` when it is one.
///
/// Both halves of what a schema states are asked — the properties the type has, and the JSON
/// type of each — and a value of another type is reported before a member outside the schema, so
/// one definition is always refused for the same reason.
pub fn schema_mismatch<'a>(
    resource_type: &str,
    configuration: &'a Value,
) -> Option<SchemaMismatch<'a>> {
    if let Some((property, declared, value)) = property_of_another_type(resource_type, configuration)
    {
        return Some(SchemaMismatch::PropertyOfAnotherType(
            property, declared, value,
        ));
    }
    property_the_schema_does_not_state(resource_type, configuration)
        .map(SchemaMismatch::MemberOutsideTheSchema)
}

/// How Config words `InvalidParameterValueException` for a resource definition that is not an
/// instance of the named resource type's CloudFormation schema.
///
/// The sentence names the RESOURCE TYPE whose schema the definition was held to — the one the
/// request itself carried — and nothing else: it quotes neither the property that did not match
/// nor the value sent, because what the caller has to provide is a definition of that type.
pub fn resource_configuration_schema_mismatch_message(resource_type: &str) -> String {
    format!(
        "The provided resource configuration doesn't match the CloudFormation Schema for \
         {resource_type} resource type."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    #[test]
    fn a_value_of_another_json_type_than_the_schema_states_is_found() {
        // Rows differ along the JSON type the schema states and the type the definition
        // wrote: every stated type, each carrying a value of another one.
        let cases: [(&str, &str, Value, Option<&str>); 10] = [
            // The boolean a subnet's `MapPublicIpOnLaunch` is, written as the text of one.
            (
                "a boolean property carrying text",
                "AWS::EC2::Subnet",
                json!({ "MapPublicIpOnLaunch": "false" }),
                Some("MapPublicIpOnLaunch"),
            ),
            (
                "a boolean property carrying a number",
                "AWS::EC2::Subnet",
                json!({ "EnableDns64": 0 }),
                Some("EnableDns64"),
            ),
            (
                "a string property carrying a boolean",
                "AWS::EC2::Subnet",
                json!({ "CidrBlock": true }),
                Some("CidrBlock"),
            ),
            (
                "an integer property carrying a fraction",
                "AWS::EC2::Volume",
                json!({ "Size": 8.5 }),
                Some("Size"),
            ),
            (
                "an array property carrying an object",
                "AWS::S3::Bucket",
                json!({ "Tags": { "Key": "owner" } }),
                Some("Tags"),
            ),
            (
                "an object property carrying an array",
                "AWS::S3::Bucket",
                json!({ "VersioningConfiguration": ["Enabled"] }),
                Some("VersioningConfiguration"),
            ),
            // Values OF the stated type, and definitions this stage does not judge.
            (
                "every property of the stated type",
                "AWS::EC2::Subnet",
                json!({
                    "VpcId": "vpc-0123456789abcdef0",
                    "CidrBlock": "10.42.1.0/24",
                    "MapPublicIpOnLaunch": false,
                    "Tags": [{ "Key": "owner", "Value": "platform" }],
                    "PrivateDnsNameOptionsOnLaunch": { "HostnameType": "ip-name" },
                }),
                None,
            ),
            (
                "a member the schema states no property for, which has no stated type to hold to",
                "AWS::EC2::Subnet",
                json!({ "AvailableIpAddressCount": 251, "State": "available" }),
                None,
            ),
            (
                "a resource type the catalogue holds no schema for",
                "MyOrg::MyService::MyResource",
                json!({ "MapPublicIpOnLaunch": "false" }),
                None,
            ),
            (
                "a property carrying no value",
                "AWS::EC2::Subnet",
                json!({ "MapPublicIpOnLaunch": Value::Null }),
                None,
            ),
        ];

        for (case, resource_type, configuration, expected) in cases {
            let found = property_of_another_type(resource_type, &configuration);
            assert_eq!(
                found.map(|(property, _, _)| property),
                expected,
                "case {case:?}: expected the mismatching property {expected:?}, got {found:?}"
            );
        }
    }

    #[test]
    fn the_refusal_names_the_resource_type_the_definition_was_held_to() {
        for resource_type in ["AWS::EC2::Subnet", "AWS::S3::Bucket", "AWS::IAM::Role"] {
            let message = resource_configuration_schema_mismatch_message(resource_type);
            assert_eq!(
                message,
                format!(
                    "The provided resource configuration doesn't match the CloudFormation \
                     Schema for {resource_type} resource type."
                ),
                "case {resource_type:?}: the sentence must name the type held to, got {message:?}"
            );
        }
    }

    #[test]
    fn a_member_the_schema_states_no_property_for_is_found() {
        // Rows differ along WHICH member is outside the schema and which recorded type's
        // whole property set is read, including a type whose row is a subset (so membership
        // is not decided) and one the catalogue holds no schema for at all.
        let cases: [(&str, &str, Value, Option<&str>); 9] = [
            // The fields a subnet's own description carries beside the type's properties.
            (
                "a describe-only field beside the type's properties",
                "AWS::EC2::Subnet",
                json!({
                    "VpcId": "vpc-0123456789abcdef0",
                    "CidrBlock": "10.42.1.0/24",
                    "AvailableIpAddressCount": 251,
                }),
                Some("AvailableIpAddressCount"),
            ),
            (
                "a describe-only field carrying no value",
                "AWS::EC2::Subnet",
                json!({ "State": Value::Null }),
                Some("State"),
            ),
            (
                "a member of another type's schema",
                "AWS::EC2::VPC",
                json!({ "CidrBlock": "10.42.0.0/16", "MapPublicIpOnLaunch": false }),
                Some("MapPublicIpOnLaunch"),
            ),
            (
                "a member no resource type states",
                "AWS::EC2::Volume",
                json!({ "Size": 8, "Name": "data" }),
                Some("Name"),
            ),
            (
                "a queue attribute the type carries under a type of its own",
                "AWS::SQS::Queue",
                json!({ "QueueName": "orders", "Policy": { "Version": "2012-10-17" } }),
                Some("Policy"),
            ),
            // Definitions every member of which the schema states, and the rows that do not
            // decide membership at all.
            (
                "every member a property of the type",
                "AWS::EC2::Subnet",
                json!({
                    "VpcId": "vpc-0123456789abcdef0",
                    "CidrBlock": "10.42.1.0/24",
                    "SubnetId": "subnet-0123456789abcdef0",
                    "MapPublicIpOnLaunch": false,
                }),
                None,
            ),
            (
                "an empty definition",
                "AWS::EC2::Subnet",
                json!({}),
                None,
            ),
            (
                "a type whose row carries only the properties whose JSON type is recorded",
                "AWS::S3::Bucket",
                json!({ "BucketName": "bucket", "ReplicationConfiguration": { "Role": "r" } }),
                None,
            ),
            (
                "a resource type the catalogue holds no schema for",
                "MyOrg::MyService::MyResource",
                json!({ "Property": "value" }),
                None,
            ),
        ];

        for (case, resource_type, configuration, expected) in cases {
            let found = property_the_schema_does_not_state(resource_type, &configuration);
            assert_eq!(
                found, expected,
                "case {case:?}: expected the member outside the schema {expected:?}, got \
                 {found:?}"
            );
        }
    }

    #[test]
    fn both_halves_of_the_schema_are_asked_of_a_definition() {
        let subnet = "AWS::EC2::Subnet";
        let of_another_type = json!({ "MapPublicIpOnLaunch": "false", "State": "available" });
        assert_eq!(
            schema_mismatch(subnet, &of_another_type),
            Some(SchemaMismatch::PropertyOfAnotherType(
                "MapPublicIpOnLaunch",
                PropertyType::Boolean,
                &json!("false"),
            )),
            "case \"a stated property of another type\": expected the type mismatch to be \
             reported first"
        );
        let outside = json!({ "MapPublicIpOnLaunch": false, "SubnetArn": "arn:aws:ec2:::subnet/s" });
        assert_eq!(
            schema_mismatch(subnet, &outside),
            Some(SchemaMismatch::MemberOutsideTheSchema("SubnetArn")),
            "case \"a member outside the schema\": expected that member to be reported"
        );
        let instance = json!({ "VpcId": "vpc-0123456789abcdef0", "MapPublicIpOnLaunch": false });
        assert_eq!(
            schema_mismatch(subnet, &instance),
            None,
            "case \"an instance of the schema\": expected no mismatch"
        );
    }

    #[test]
    fn the_catalogue_states_one_json_type_per_property() {
        for schema in RESOURCE_SCHEMA_PROPERTIES {
            let resource_type = schema.resource_type;
            let mut seen: Vec<&str> = schema
                .properties
                .iter()
                .map(|(property, _)| *property)
                .collect();
            let declared = seen.len();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(
                seen.len(),
                declared,
                "case {resource_type:?}: a property may be stated one JSON type, got \
                 {:?}",
                schema.properties
            );
            assert!(
                !schema.properties.is_empty(),
                "case {resource_type:?}: a recorded schema states at least one property"
            );
        }
    }
}
