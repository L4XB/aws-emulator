// SPDX-License-Identifier: CC0-1.0

//! The test templates this service PUBLISHES: one row per AWS-recommended test, carrying the
//! fault actions that test runs and the parameter schema it accepts.
//!
//! The rows are SERVICE-OWNED content rather than per-account state — their ARNs carry the
//! `aws` account segment ([`super::SERVICE_OWNED_ACCOUNT`]) and this model publishes no
//! operation that creates, updates or deletes one — so each row carries what the service
//! publishes for that template: the fault actions in the published order, each under the FIS
//! action id it is published as and described by what that action does, and every parameter
//! with its published description, data type, required flag, value ceiling and default value.
//! A client renders, diffs and selects on this content, and it is also the contract
//! `CreateTest` and `UpdateTest` hold a test's parameter map to
//! ([`super::parameter_rejection`]), so it is carried VERBATIM and never re-worded.
//!
//! What more than one template publishes is ONE row here, referenced by each template that
//! publishes it — [`DURATION`] and [`DEPENDENCIES`] among the parameters,
//! [`DEPENDENCY_TRAFFIC_ACTIONS`] among the actions — so the same parameter or the same fault
//! action cannot be described two ways depending on which template is read. A row a single
//! template publishes is still written once, beside the rest of its schema.
//!
//! The resource type each action targets is NOT written here: that is a fact about the FIS
//! action the id names, which [`super::fis_action_resource_type`] resolves from the one action
//! catalog this crate holds ([`super::FIS_ACTION_CATALOG`]), so a published template and a
//! custom one report the same resource type for the same action.

use super::*;

/// `duration`, the span every published template injects its fault actions for.
///
/// SOURCE: the schema AWS publishes for these templates — its description, its default of
/// `30` and its single value are published facets of the parameter, not values of one run, so
/// a caller that configures a test from the schema reads the same default the service applies.
const DURATION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "duration",
    description: "Duration of the impairment in minutes.",
    parameter_type: PARAMETER_TYPE_INTEGER,
    required: false,
    default_value: Some("30"),
    max_values: Some(1),
};

/// `dependencies`, the dependencies of the service a published template impairs.
///
/// SOURCE: the published schema — a list of DNS domain names, published with a ceiling of 40
/// of them, which is the template's own ceiling rather than the modelled bound on one
/// `TestParameters` value list.
const DEPENDENCIES: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "dependencies",
    description: "DNS domain names to block. Auto-populated from dependency discovery if \
                  enabled.",
    parameter_type: PARAMETER_TYPE_STRING_LIST,
    required: false,
    default_value: None,
    max_values: Some(40),
};

/// `availabilityZone`, the Availability Zone the Availability Zone recovery template impairs:
/// the template simulates the impairment OF one, so the published schema REQUIRES it — there
/// is no Zone for the test to act on until the configuration names one.
const AVAILABILITY_ZONE: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "availabilityZone",
    description: "Choose the Availability Zone to impair during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `region`, the Region the dependency-validation template validates dependencies in.
///
/// Published by that template alone: the templates that act on more than one Region name each
/// of those Regions by the part it plays in the test ([`IMPAIRED_REGION`],
/// [`RECOVERY_REGION`], [`ISOLATED_REGION`], [`DESTINATION_REGION`]) rather than through one
/// generic `region`.
const REGION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "region",
    description: "Choose a Region in your service to validate dependencies during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `isolatedRegion`, the Region the Multi-Region isolation template cuts off from another.
const ISOLATED_REGION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "isolatedRegion",
    description: "Choose the Region to isolate during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `destinationRegion`, the Region the Multi-Region isolation template cuts connectivity to.
const DESTINATION_REGION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "destinationRegion",
    description: "Choose the Region to isolate from during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `impairedRegion`, the Region the Multi-Region recovery template impairs.
const IMPAIRED_REGION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "impairedRegion",
    description: "Choose the Region to impair during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `recoveryRegion`, the Region the Multi-Region recovery template recovers into.
const RECOVERY_REGION: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "recoveryRegion",
    description: "Choose the Region to recover during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: true,
    default_value: None,
    max_values: Some(1),
};

/// `regionSwitchPlan`, the Application Recovery Controller plan the Multi-Region recovery
/// template executes: optional, because a service that recovers without one is still
/// exercising the capability the template validates.
const REGION_SWITCH_PLAN: TestTemplateParameterSpec = TestTemplateParameterSpec {
    name: "regionSwitchPlan",
    description: "Choose a Region Switch Plan from ARC to execute during the test.",
    parameter_type: PARAMETER_TYPE_STRING,
    required: false,
    default_value: None,
    max_values: Some(1),
};

/// The parameters the Availability Zone recovery template accepts.
const AZ_RECOVERY_PARAMETERS: &[TestTemplateParameterSpec] = &[AVAILABILITY_ZONE, DURATION];

/// The parameters the dependency-validation template accepts.
const DEPENDENCY_VALIDATION_PARAMETERS: &[TestTemplateParameterSpec] =
    &[DEPENDENCIES, DURATION, REGION];

/// The parameters the Multi-Region isolation template accepts: which Region is isolated and
/// which Region it is isolated FROM, beside the dependencies and the span every published
/// template takes.
const MULTI_REGION_ISOLATION_PARAMETERS: &[TestTemplateParameterSpec] =
    &[DEPENDENCIES, DESTINATION_REGION, DURATION, ISOLATED_REGION];

/// The parameters the Multi-Region recovery template accepts: which Region is impaired, which
/// Region the service recovers into, and the Region Switch plan to execute, beside the
/// dependencies and the span.
const MULTI_REGION_RECOVERY_PARAMETERS: &[TestTemplateParameterSpec] = &[
    DEPENDENCIES,
    DURATION,
    IMPAIRED_REGION,
    RECOVERY_REGION,
    REGION_SWITCH_PLAN,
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
        description: "Shifts traffic away from the impaired AZ for the resources ARC manages.",
    },
];

/// The fault actions that drop the traffic from a service's compute to the dependencies the
/// test selects, on each of the three compute kinds a published template covers.
///
/// Published by the dependency-validation template and by the Multi-Region recovery template
/// alike — the dependencies of a service are impaired the same way whichever capability is
/// being validated — so both rows reference this one list.
const DEPENDENCY_TRAFFIC_ACTIONS: &[TestActionSpec] = &[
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
        description: "Blocks cross-Region traffic from the targeted subnets to the destination \
                      Region.",
    },
    TestActionSpec {
        action_id: "aws:network:disrupt-vpc-endpoint",
        description: "Blocks traffic to the targeted VPC endpoints in the destination Region.",
    },
    TestActionSpec {
        action_id: "aws:s3:bucket-pause-replication",
        description: "Pauses replication of the targeted buckets to the destination Region.",
    },
    TestActionSpec {
        action_id: "aws:dynamodb:global-table-pause-replication",
        description: "Pauses replication of the targeted global tables to the destination \
                      Region.",
    },
    TestActionSpec {
        action_id: "aws:memorydb:multi-region-cluster-pause-replication",
        description: "Pauses replication of the targeted multi-Region clusters to the \
                      destination Region.",
    },
    DEPENDENCY_TRAFFIC_ACTIONS[0],
    DEPENDENCY_TRAFFIC_ACTIONS[1],
    DEPENDENCY_TRAFFIC_ACTIONS[2],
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
        actions: DEPENDENCY_TRAFFIC_ACTIONS,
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
        actions: DEPENDENCY_TRAFFIC_ACTIONS,
        test_boundary: TEST_BOUNDARY_MULTI_REGION,
        evaluation_criteria: EVALUATION_CRITERIA_RTO,
    },
];
