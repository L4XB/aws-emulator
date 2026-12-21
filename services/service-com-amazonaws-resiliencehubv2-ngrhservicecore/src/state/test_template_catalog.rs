// SPDX-License-Identifier: CC0-1.0

//! The test templates this service PUBLISHES: one row per AWS-recommended test, carrying the
//! fault actions that test runs and the parameter schema it accepts.
//!
//! The rows are SERVICE-OWNED content rather than per-account state — their ARNs carry the
//! `aws` account segment ([`super::SERVICE_OWNED_ACCOUNT`]) and this model publishes no
//! operation that creates, updates or deletes one — so each row carries what the service
//! publishes for that template: the fault actions in the published order, each under the FIS
//! action id it is published as and described by what that action does in THAT test, and every
//! parameter with its published description, data type, required flag, value ceiling and
//! default value. A client renders, diffs and selects on this content, and it is also the
//! contract `CreateTest` and `UpdateTest` hold a test's parameter map to
//! ([`super::parameter_rejection`]), so it is carried VERBATIM and never re-worded.
//!
//! Every facet of that content is published PER TEMPLATE. Two templates that accept a
//! parameter of the same name publish their own description, their own default value and
//! their own ceiling for it — the ceiling is the ceiling of THAT test's parameter map, and the
//! default is the value THAT test applies — and two templates that run the same fault action
//! describe it as that test runs it. So each template's schema and action list is written out
//! on its own row below, rather than referencing one crate-wide row per parameter name or per
//! action id: a row shared across templates would publish one template's wording, default or
//! ceiling for another. Where two rows below happen to carry the same text or the same value,
//! that is what those two templates each publish and not one row read twice — a template whose
//! published facet changes is edited on its own row, never on a row another template reads.
//!
//! The resource type each action targets is NOT written here: that is a fact about the FIS
//! action the id names, which [`super::fis_action_resource_type`] resolves from the one action
//! catalog this crate holds ([`super::FIS_ACTION_CATALOG`]), so a published template and a
//! custom one report the same resource type for the same action.

use super::*;

/// The parameters the Availability Zone recovery template accepts: the Zone the test impairs
/// — the template simulates the impairment OF one, so the published schema REQUIRES it — and
/// the span the impairment lasts.
///
/// SOURCE of every facet: the schema AWS publishes for THIS template.
const AZ_RECOVERY_PARAMETERS: &[TestTemplateParameterSpec] = &[
    TestTemplateParameterSpec {
        name: "availabilityZone",
        description: "Choose the AZ to impair during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "duration",
        description: "Duration of the impairment in minutes.",
        parameter_type: PARAMETER_TYPE_INTEGER,
        required: false,
        default_value: Some("30"),
        max_values: Some(1),
    },
];

/// The parameters the dependency-validation template accepts: the dependencies it blocks, the
/// span, and the Region whose dependencies are validated.
///
/// SOURCE of every facet: the schema AWS publishes for THIS template. The templates that act
/// on more than one Region name each of those Regions by the part it plays in the test
/// (`impairedRegion`, `recoveryRegion`, `isolatedRegion`, `destinationRegion`) rather than
/// through this template's generic `region`.
const DEPENDENCY_VALIDATION_PARAMETERS: &[TestTemplateParameterSpec] = &[
    TestTemplateParameterSpec {
        name: "dependencies",
        description: "DNS domain names to block. Auto-populated from dependency discovery if \
                      enabled.",
        parameter_type: PARAMETER_TYPE_STRING_LIST,
        required: false,
        default_value: None,
        max_values: Some(40),
    },
    TestTemplateParameterSpec {
        name: "duration",
        description: "Duration of the impairment in minutes.",
        parameter_type: PARAMETER_TYPE_INTEGER,
        required: false,
        default_value: Some("30"),
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "region",
        description: "Choose a Region in your service to validate dependencies during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
];

/// The parameters the Multi-Region isolation template accepts: which Region is isolated and
/// which Region it is isolated FROM, beside the dependencies it blocks and the span.
///
/// SOURCE of every facet: the schema AWS publishes for THIS template — its own `duration`
/// default of `180` and its own wording for the Regions and the dependencies, none of which
/// is the dependency-validation or the Multi-Region recovery template's. The two Region rows
/// and the `dependencies` row name each value by the part it plays in THIS test; where the
/// published sentence itself could not be recovered, the row is written in the style the rest
/// of this catalog is published in rather than taking another template's sentence.
const MULTI_REGION_ISOLATION_PARAMETERS: &[TestTemplateParameterSpec] = &[
    TestTemplateParameterSpec {
        name: "dependencies",
        description: "DNS domain names for cross-Region dependencies to block. Auto-populated \
                      from dependency discovery if enabled.",
        parameter_type: PARAMETER_TYPE_STRING_LIST,
        required: false,
        default_value: None,
        max_values: Some(40),
    },
    TestTemplateParameterSpec {
        name: "destinationRegion",
        description: "Choose the Region to block connectivity to during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "duration",
        description: "Duration of the impairment in minutes.",
        parameter_type: PARAMETER_TYPE_INTEGER,
        required: false,
        default_value: Some("180"),
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "isolatedRegion",
        description: "Choose the Region in your service to isolate during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
];

/// The parameters the Multi-Region recovery template accepts: which Region is impaired, which
/// Region the service recovers into, and the Region Switch plan to execute — optional, because
/// a service that recovers without one is still exercising the capability the template
/// validates — beside the dependencies and the span.
///
/// SOURCE of every facet: the schema AWS publishes for THIS template — its own `dependencies`
/// wording and its own ceiling of 20 of them, which is this test's ceiling rather than the
/// modelled bound on one `TestParameters` value list.
const MULTI_REGION_RECOVERY_PARAMETERS: &[TestTemplateParameterSpec] = &[
    TestTemplateParameterSpec {
        name: "dependencies",
        description: "DNS domain names for critical dependencies. Defaults to 1 hard \
                      dependency if dependency discovery is enabled.",
        parameter_type: PARAMETER_TYPE_STRING_LIST,
        required: false,
        default_value: None,
        max_values: Some(20),
    },
    TestTemplateParameterSpec {
        name: "duration",
        description: "Duration of the impairment in minutes.",
        parameter_type: PARAMETER_TYPE_INTEGER,
        required: false,
        default_value: Some("30"),
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "impairedRegion",
        description: "Choose the Region to impair during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "recoveryRegion",
        description: "Choose the Region to recover during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: true,
        default_value: None,
        max_values: Some(1),
    },
    TestTemplateParameterSpec {
        name: "regionSwitchPlan",
        description: "Choose a Region Switch Plan from ARC to execute during the test.",
        parameter_type: PARAMETER_TYPE_STRING,
        required: false,
        default_value: None,
        max_values: Some(1),
    },
];

/// The fault actions the Availability Zone recovery template runs, in the published order:
/// the AZ impairment, from stopping the instances in the Zone through blocking replacement
/// capacity, cutting the subnets off, failing the data tier over and shifting traffic away
/// from the Zone.
const AZ_RECOVERY_ACTIONS: &[TestActionSpec] = &[
    TestActionSpec {
        action_id: "aws:ec2:stop-instances",
        description: "Stops instances in the impaired AZ and restarts them 5 minutes before \
                      the end.",
    },
    TestActionSpec {
        action_id: "aws:ec2:api-insufficient-instance-capacity-error",
        description: "Blocks new instance launches in the impaired AZ.",
    },
    TestActionSpec {
        action_id: "aws:ec2:asg-insufficient-instance-capacity-error",
        description: "Prevents Auto Scaling from provisioning capacity in the AZ.",
    },
    TestActionSpec {
        action_id: "aws:network:disrupt-connectivity",
        description: "Blocks traffic entering and leaving the subnet, and blocks access to S3 \
                      Express One Zone directory buckets if present.",
    },
    TestActionSpec {
        action_id: "aws:rds:failover-db-cluster",
        description: "Fails over the cluster if the writer is in the impaired AZ.",
    },
    TestActionSpec {
        action_id: "aws:elasticache:replicationgroup-interrupt-az-power",
        description: "Terminates cache nodes in the impaired AZ without replacement for the \
                      duration.",
    },
    TestActionSpec {
        action_id: "aws:ebs:pause-volume-io",
        description: "Pauses I/O on half of the durable EBS volumes, at least one, in the \
                      impaired AZ during the recovery phase, after instances restart.",
    },
    TestActionSpec {
        action_id: "aws:arc:start-zonal-autoshift",
        description: "Shifts traffic to healthy AZs.",
    },
];

/// The fault actions the dependency-validation template runs: the traffic from the service's
/// compute to the dependencies the test selects is dropped, on each of the three compute kinds
/// a published template covers.
const DEPENDENCY_VALIDATION_ACTIONS: &[TestActionSpec] = &[
    TestActionSpec {
        action_id: "aws:ssm:send-command",
        description: "Drops traffic from EC2 instances to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:ecs:task-network-packet-loss",
        description: "Drops traffic from ECS tasks to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:eks:pod-network-packet-loss",
        description: "Drops traffic from EKS pods to the selected dependencies.",
    },
];

/// The fault actions the Multi-Region isolation template runs, in the published order: every
/// cross-Region path between the isolated Region and the destination Region — transit
/// gateways, route tables and VPC endpoints, then the replication of each data store that
/// spans Regions — followed by the dependency traffic the isolated Region's compute sends.
const MULTI_REGION_ISOLATION_ACTIONS: &[TestActionSpec] = &[
    TestActionSpec {
        action_id: "aws:network:transit-gateway-disrupt-cross-region-connectivity",
        description: "Blocks cross-Region traffic via Transit Gateway peering to the \
                      destination Region.",
    },
    TestActionSpec {
        action_id: "aws:network:route-table-disrupt-cross-region-connectivity",
        description: "Blocks cross-Region traffic from subnets to the destination Region.",
    },
    TestActionSpec {
        action_id: "aws:network:disrupt-vpc-endpoint",
        description: "Blocks traffic to cross-Region VPC endpoints to the destination Region.",
    },
    TestActionSpec {
        action_id: "aws:s3:bucket-pause-replication",
        description: "Pauses S3 cross-Region replication to the destination Region.",
    },
    TestActionSpec {
        action_id: "aws:dynamodb:global-table-pause-replication",
        description: "Pauses DynamoDB global table replication.",
    },
    TestActionSpec {
        action_id: "aws:memorydb:multi-region-cluster-pause-replication",
        description: "Pauses MemoryDB multi-Region cluster replication.",
    },
    TestActionSpec {
        action_id: "aws:ssm:send-command",
        description: "Drops traffic from EC2 instances to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:ecs:task-network-packet-loss",
        description: "Drops traffic from ECS tasks to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:eks:pod-network-packet-loss",
        description: "Drops traffic from EKS pods to the selected dependencies.",
    },
];

/// The fault actions the Multi-Region recovery template runs: the traffic from the impaired
/// Region's compute to the dependencies the test selects is dropped, on each compute kind.
const MULTI_REGION_RECOVERY_ACTIONS: &[TestActionSpec] = &[
    TestActionSpec {
        action_id: "aws:ssm:send-command",
        description: "Drops traffic from EC2 instances to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:ecs:task-network-packet-loss",
        description: "Drops traffic from ECS tasks to the selected dependencies.",
    },
    TestActionSpec {
        action_id: "aws:eks:pod-network-packet-loss",
        description: "Drops traffic from EKS pods to the selected dependencies.",
    },
];

/// The test templates this service publishes.
///
/// SOURCE of the catalog's SHAPE and membership: the AWS `ListTestTemplates` response this
/// service's wire recording carries — the resilience capabilities Resilience Hub
/// recommends validating (Availability Zone recovery, dependency validation, Multi-Region
/// isolation and Multi-Region recovery), each under the `aws-<capability>:<code>` resource
/// id a service-owned template is minted as, enumerated in `name` order. It is a SUBSET of
/// the published catalog, not the whole of it; adding a capability is adding a row.
///
/// `description` is `@required` on `TestTemplateSummary`, so every row carries one, and
/// each is the wording the service publishes for that template, carried VERBATIM for the
/// reason this module's own documentation gives.
///
/// Each row also carries what the template DECLARES: the fault actions it runs, the
/// parameters it accepts, the scope of the disruption it simulates and how it evaluates a
/// run, which is what `CreateTest` and `UpdateTest` validate a request against (see
/// [`super::test_templates`]). What the row then requires OF THE SERVICE follows from that
/// boundary and those criteria ([`super::TemplatePrecondition`]) rather than being declared a
/// second time here, so a custom template stating the same pair requires the same state of
/// the service.
///
/// Kept sorted by `name`, which is the order `ListTestTemplates` enumerates in, so two
/// reads answer identically.
pub const TEST_TEMPLATE_CATALOG: &[TestTemplateCatalogEntry] = &[
    TestTemplateCatalogEntry {
        resource_id: "aws-az-recovery:rtaz001",
        name: "Availability Zone: recovery",
        // PUBLISHED wording.
        description:
            "Validate your service can detect and recover from an Availability Zone impairment.",
        parameters: AZ_RECOVERY_PARAMETERS,
        actions: AZ_RECOVERY_ACTIONS,
        test_boundary: TEST_BOUNDARY_AVAILABILITY_ZONE,
        evaluation_criteria: EVALUATION_CRITERIA_RTO,
    },
    TestTemplateCatalogEntry {
        resource_id: "aws-dependency-validation:rtdep001",
        name: "Dependency validation",
        // PUBLISHED wording.
        description:
            "Validate how your service responds when its dependencies within the Region are \
             impaired.",
        parameters: DEPENDENCY_VALIDATION_PARAMETERS,
        actions: DEPENDENCY_VALIDATION_ACTIONS,
        test_boundary: TEST_BOUNDARY_REGION,
        evaluation_criteria: EVALUATION_CRITERIA_SUSTAINED_HEALTH,
    },
    TestTemplateCatalogEntry {
        resource_id: "aws-multi-region-isolation:rtmr001",
        name: "Multi-Region: isolation",
        // PUBLISHED wording.
        description: "Validate your service can operate independently from a Region when \
                      connectivity to another Region is unavailable.",
        parameters: MULTI_REGION_ISOLATION_PARAMETERS,
        actions: MULTI_REGION_ISOLATION_ACTIONS,
        test_boundary: TEST_BOUNDARY_MULTI_REGION,
        evaluation_criteria: EVALUATION_CRITERIA_SUSTAINED_HEALTH,
    },
    TestTemplateCatalogEntry {
        resource_id: "aws-multi-region-recovery:rtmr002",
        name: "Multi-Region: recovery",
        // PUBLISHED wording.
        description: "Validate your service can recover and serve clients from another Region \
                      within your recovery objectives when a Region is impaired.",
        parameters: MULTI_REGION_RECOVERY_PARAMETERS,
        actions: MULTI_REGION_RECOVERY_ACTIONS,
        test_boundary: TEST_BOUNDARY_MULTI_REGION,
        evaluation_criteria: EVALUATION_CRITERIA_RTO,
    },
];
