// SPDX-License-Identifier: CC0-1.0

//! What a PUBLISHED test template reports, and what a create of a test from it is held to:
//! `ListTestTemplates` -> `GetTestTemplate` -> `CreateTest`.
//!
//! The rule under test: the content of a service-owned catalog row is published PER TEMPLATE,
//! so a read of one reports that template's own fault actions — in the published order, each
//! with the description of what that action does in THAT test and the resource type the FIS
//! action itself targets — and that template's own parameter schema, with every modelled facet
//! of each parameter (`description`, `type`, `required`, `maxValues`, `defaultValue`). Two
//! templates are never served one another's content, and a parameter NAME two templates both
//! publish carries each template's own wording, own default value and own value ceiling —
//! the ceiling is the ceiling of that test's own parameter map.
//!
//! The schema is not decoration: it is the contract `CreateTest` holds a configuration to, so
//! the same reading says which parameter names a create may state and which of them it must
//! state — a create naming the parameters its template publishes is served, and one naming a
//! parameter another template publishes is refused.
//!
//! The suites are TABLES over the whole catalog — every published template, not only the one
//! a recording happened to read — and the rows differ along the capability the template
//! validates, so they differ along how many actions it runs, which resource types those
//! actions target, and which parameters it requires.

use serde_json::{json, Value};

use crate::test_configuration::{
    assert_refusal, create_policy, create_service_in, create_test, emulator, required_parameters,
    template_arn, test_of, AVAILABILITY_ZONE, AZ_RECOVERY_TEMPLATE,
    DEPENDENCY_VALIDATION_TEMPLATE, MULTI_REGION_ISOLATION_TEMPLATE,
    MULTI_REGION_RECOVERY_TEMPLATE, REGION, SECOND_REGION,
};
use crate::test_parameter_contract::get_test_template;

/// One parameter as the published schema declares it: its name, the description published for
/// it BY THIS TEMPLATE, its `ParameterType`, whether it is required, the ceiling on how many
/// values it accepts and its default value.
struct PublishedParameter {
    name: &'static str,
    description: &'static str,
    kind: &'static str,
    required: bool,
    max_values: Option<i64>,
    default_value: Option<&'static str>,
}

/// One published template: the catalog id its ARN carries, the fault actions it runs as
/// `(actionId, description)` in the published order, and the parameters it accepts.
struct PublishedTemplate {
    case: &'static str,
    resource_id: &'static str,
    actions: &'static [(&'static str, &'static str)],
    parameters: &'static [PublishedParameter],
}

/// The catalog as the service publishes it.
///
/// SOURCE: the `GetTestTemplate` responses AWS answers for these templates — the fault actions
/// each capability is exercised with, under the FIS action ids they are published as and with
/// the published description of what each action does, and the parameter schema each template
/// publishes. The resource type an action targets is NOT written out here: it is a fact about
/// the FIS action, read through `fis_action_resource_type` below so this table and the
/// service's own catalog cannot disagree about it.
fn published_catalog() -> Vec<PublishedTemplate> {
    vec![
        PublishedTemplate {
            case: "Availability Zone recovery",
            resource_id: AZ_RECOVERY_TEMPLATE,
            actions: &[
                (
                    "aws:ec2:stop-instances",
                    "Stops instances in the impaired AZ and restarts them 5 minutes before the \
                     end.",
                ),
                (
                    "aws:ec2:api-insufficient-instance-capacity-error",
                    "Blocks new instance launches in the impaired AZ.",
                ),
                (
                    "aws:ec2:asg-insufficient-instance-capacity-error",
                    "Prevents Auto Scaling from provisioning capacity in the AZ.",
                ),
                (
                    "aws:network:disrupt-connectivity",
                    "Blocks traffic entering and leaving the subnet, and blocks access to S3 \
                     Express One Zone directory buckets if present.",
                ),
                (
                    "aws:rds:failover-db-cluster",
                    "Fails over the cluster if the writer is in the impaired AZ.",
                ),
                (
                    "aws:elasticache:replicationgroup-interrupt-az-power",
                    "Terminates cache nodes in the impaired AZ without replacement for the \
                     duration.",
                ),
                (
                    "aws:ebs:pause-volume-io",
                    "Pauses I/O on half of the durable EBS volumes, at least one, in the \
                     impaired AZ during the recovery phase, after instances restart.",
                ),
                ("aws:arc:start-zonal-autoshift", "Shifts traffic to healthy AZs."),
            ],
            parameters: &[
                PublishedParameter {
                    name: "availabilityZone",
                    description: "Choose the AZ to impair during the test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
                PublishedParameter {
                    name: "duration",
                    description: "Duration of the impairment in minutes.",
                    kind: "INTEGER",
                    required: false,
                    max_values: Some(1),
                    default_value: Some("30"),
                },
            ],
        },
        PublishedTemplate {
            case: "dependency validation",
            resource_id: DEPENDENCY_VALIDATION_TEMPLATE,
            actions: DEPENDENCY_TRAFFIC_ACTIONS,
            parameters: &[
                PublishedParameter {
                    name: "dependencies",
                    description: "DNS domain names to block. Auto-populated from dependency \
                                  discovery if enabled.",
                    kind: "STRING_LIST",
                    required: false,
                    max_values: Some(40),
                    default_value: None,
                },
                PublishedParameter {
                    name: "duration",
                    description: "Duration of the impairment in minutes.",
                    kind: "INTEGER",
                    required: false,
                    max_values: Some(1),
                    default_value: Some("30"),
                },
                PublishedParameter {
                    name: "region",
                    description: "Choose a Region in your service to validate dependencies \
                                  during the test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
            ],
        },
        PublishedTemplate {
            case: "Multi-Region isolation",
            resource_id: MULTI_REGION_ISOLATION_TEMPLATE,
            actions: MULTI_REGION_ISOLATION_ACTIONS,
            parameters: &[
                PublishedParameter {
                    name: "dependencies",
                    description: "DNS domain names for cross-Region dependencies to block. \
                                  Auto-populated from dependency discovery if enabled.",
                    kind: "STRING_LIST",
                    required: false,
                    max_values: Some(40),
                    default_value: None,
                },
                PublishedParameter {
                    name: "destinationRegion",
                    description: "Choose the Region to block connectivity to during the test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
                PublishedParameter {
                    name: "duration",
                    description: "Duration of the impairment in minutes.",
                    kind: "INTEGER",
                    required: false,
                    max_values: Some(1),
                    // This test's OWN default span, six times the AZ-recovery template's.
                    default_value: Some("180"),
                },
                PublishedParameter {
                    name: "isolatedRegion",
                    description: "Choose the Region in your service to isolate during the \
                                  test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
            ],
        },
        PublishedTemplate {
            case: "Multi-Region recovery",
            resource_id: MULTI_REGION_RECOVERY_TEMPLATE,
            actions: DEPENDENCY_TRAFFIC_ACTIONS,
            parameters: &[
                PublishedParameter {
                    name: "dependencies",
                    description: "DNS domain names for critical dependencies. Defaults to 1 \
                                  hard dependency if dependency discovery is enabled.",
                    kind: "STRING_LIST",
                    required: false,
                    // This test's OWN ceiling, half the dependency-validation template's.
                    max_values: Some(20),
                    default_value: None,
                },
                PublishedParameter {
                    name: "duration",
                    description: "Duration of the impairment in minutes.",
                    kind: "INTEGER",
                    required: false,
                    max_values: Some(1),
                    default_value: Some("30"),
                },
                PublishedParameter {
                    name: "impairedRegion",
                    description: "Choose the Region to impair during the test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
                PublishedParameter {
                    name: "recoveryRegion",
                    description: "Choose the Region to recover during the test.",
                    kind: "STRING",
                    required: true,
                    max_values: Some(1),
                    default_value: None,
                },
                PublishedParameter {
                    name: "regionSwitchPlan",
                    description: "Choose a Region Switch Plan from ARC to execute during the \
                                  test.",
                    kind: "STRING",
                    required: false,
                    max_values: Some(1),
                    default_value: None,
                },
            ],
        },
    ]
}

/// The fault actions that drop a service's traffic to the dependencies the test selects, on
/// each compute kind. More than one published template runs them, and each of those templates
/// publishes the same wording for them, so the expectation is written once here.
const DEPENDENCY_TRAFFIC_ACTIONS: &[(&str, &str)] = &[
    (
        "aws:ssm:send-command",
        "Drops traffic from EC2 instances to the selected dependencies.",
    ),
    (
        "aws:ecs:task-network-packet-loss",
        "Drops traffic from ECS tasks to the selected dependencies.",
    ),
    (
        "aws:eks:pod-network-packet-loss",
        "Drops traffic from EKS pods to the selected dependencies.",
    ),
];

/// The fault actions the Multi-Region isolation template runs: every cross-Region path
/// between the isolated Region and the destination Region, then the dependency traffic the
/// isolated Region's compute sends.
const MULTI_REGION_ISOLATION_ACTIONS: &[(&str, &str)] = &[
    (
        "aws:network:transit-gateway-disrupt-cross-region-connectivity",
        "Blocks cross-Region traffic via Transit Gateway peering to the destination Region.",
    ),
    (
        "aws:network:route-table-disrupt-cross-region-connectivity",
        "Blocks cross-Region traffic from subnets to the destination Region.",
    ),
    (
        "aws:network:disrupt-vpc-endpoint",
        "Blocks traffic to cross-Region VPC endpoints to the destination Region.",
    ),
    (
        "aws:s3:bucket-pause-replication",
        "Pauses S3 cross-Region replication to the destination Region.",
    ),
    (
        "aws:dynamodb:global-table-pause-replication",
        "Pauses DynamoDB global table replication.",
    ),
    (
        "aws:memorydb:multi-region-cluster-pause-replication",
        "Pauses MemoryDB multi-Region cluster replication.",
    ),
    DEPENDENCY_TRAFFIC_ACTIONS[0],
    DEPENDENCY_TRAFFIC_ACTIONS[1],
    DEPENDENCY_TRAFFIC_ACTIONS[2],
];

/// The `testTemplate` member of a served read.
async fn read_template(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Value {
    let (status, body) = get_test_template(router, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {body:?}"
    );
    let template = body["testTemplate"].clone();
    assert!(
        template.is_object(),
        "case {case:?}: the @required testTemplate member is absent from {body:?}"
    );
    template
}

/// The resource type each fault action a published template runs TARGETS, written out as
/// literals rather than read back through the crate's own resolver, so a mapping that names the
/// wrong resource class fails here instead of being re-asserted.
///
/// SOURCE: the AWS Fault Injection Service actions reference — the resource an action's target
/// holds, rendered as the CloudFormation resource type this service reports resource types as.
/// The zonal autoshift acts on the resources registered with Application Recovery Controller for
/// zonal shift, so it targets that managed resource rather than a load balancer behind one.
const ACTION_RESOURCE_TYPES: &[(&str, &str)] = &[
    (
        "aws:arc:start-zonal-autoshift",
        "AWS::ARC::ZonalShiftManagedResource",
    ),
    ("aws:dynamodb:global-table-pause-replication", "AWS::DynamoDB::GlobalTable"),
    ("aws:ebs:pause-volume-io", "AWS::EC2::Volume"),
    (
        "aws:ec2:api-insufficient-instance-capacity-error",
        "AWS::IAM::Role",
    ),
    (
        "aws:ec2:asg-insufficient-instance-capacity-error",
        "AWS::AutoScaling::AutoScalingGroup",
    ),
    ("aws:ec2:stop-instances", "AWS::EC2::Instance"),
    ("aws:ecs:task-network-packet-loss", "AWS::ECS::Task"),
    ("aws:eks:pod-network-packet-loss", "AWS::EKS::Pod"),
    (
        "aws:elasticache:replicationgroup-interrupt-az-power",
        "AWS::ElastiCache::ReplicationGroup",
    ),
    (
        "aws:memorydb:multi-region-cluster-pause-replication",
        "AWS::MemoryDB::MultiRegionCluster",
    ),
    ("aws:network:disrupt-connectivity", "AWS::EC2::Subnet"),
    ("aws:network:disrupt-vpc-endpoint", "AWS::EC2::VPCEndpoint"),
    (
        "aws:network:route-table-disrupt-cross-region-connectivity",
        "AWS::EC2::Subnet",
    ),
    (
        "aws:network:transit-gateway-disrupt-cross-region-connectivity",
        "AWS::EC2::TransitGateway",
    ),
    ("aws:rds:failover-db-cluster", "AWS::RDS::DBCluster"),
    ("aws:s3:bucket-pause-replication", "AWS::S3::Bucket"),
    ("aws:ssm:send-command", "AWS::EC2::Instance"),
];

/// The resource type [`ACTION_RESOURCE_TYPES`] publishes for `action_id`.
fn action_resource_type(case: &str, action_id: &str) -> &'static str {
    ACTION_RESOURCE_TYPES
        .iter()
        .find(|(published, _)| *published == action_id)
        .map(|(_, resource_type)| *resource_type)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {action_id} has no published target resource type")
        })
}

/// RULE: a published template reports its OWN fault actions — in the published order, each
/// carrying the description of what the action does in that test and the resource type the FIS
/// action itself targets — and its OWN parameter schema, every modelled facet included, the
/// published wording among them.
#[tokio::test]
async fn each_published_template_reports_the_content_it_publishes() {
    let router = emulator();

    for row in published_catalog() {
        let case = row.case;
        let arn = template_arn(&router, row.resource_id).await;
        let template = read_template(&router, case, &arn).await;

        let reported_actions = template["actions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no actions in {template:?}"));
        let wanted_actions: Vec<Value> = row
            .actions
            .iter()
            .map(|(action_id, description)| {
                let resource_type = action_resource_type(case, action_id);
                json!({
                    "actionId": action_id,
                    "description": description,
                    "resourceType": resource_type,
                })
            })
            .collect();
        assert_eq!(
            reported_actions, &wanted_actions,
            "case {case:?}: expected the published fault actions {wanted_actions:?}, got \
             {reported_actions:?}"
        );

        let reported_parameters = template["parameters"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no parameters in {template:?}"));
        let wanted_parameters: Vec<Value> = row
            .parameters
            .iter()
            .map(|parameter| {
                let mut wanted = json!({
                    "name": parameter.name,
                    "description": parameter.description,
                    "type": parameter.kind,
                    "required": parameter.required,
                });
                if let Some(max_values) = parameter.max_values {
                    wanted["maxValues"] = json!(max_values);
                }
                if let Some(default_value) = parameter.default_value {
                    wanted["defaultValue"] = json!(default_value);
                }
                wanted
            })
            .collect();
        assert_eq!(
            reported_parameters, &wanted_parameters,
            "case {case:?}: expected the published parameter schema {wanted_parameters:?}, got \
             {reported_parameters:?}"
        );
    }
}

/// One row of the per-template facet table: a parameter NAME more than one published template
/// accepts, the facet of it those templates publish DIFFERENTLY, and the value each of them
/// publishes for that facet.
struct PerTemplateFacet {
    case: &'static str,
    parameter: &'static str,
    facet: &'static str,
    published: &'static [(&'static str, &'static str)],
}

/// The facets more than one published template publishes a parameter of the same NAME with.
///
/// SOURCE: the `GetTestTemplate` responses AWS answers for these templates — the ceiling a
/// test holds its own `dependencies` list to, the default span a test pre-fills, and the
/// wording each test describes the same parameter name with.
const PER_TEMPLATE_FACETS: &[PerTemplateFacet] = &[
    PerTemplateFacet {
        case: "the ceiling each test holds its own dependencies list to",
        parameter: "dependencies",
        facet: "maxValues",
        published: &[
            (DEPENDENCY_VALIDATION_TEMPLATE, "40"),
            (MULTI_REGION_ISOLATION_TEMPLATE, "40"),
            (MULTI_REGION_RECOVERY_TEMPLATE, "20"),
        ],
    },
    PerTemplateFacet {
        case: "the span each test offers as its default duration",
        parameter: "duration",
        facet: "defaultValue",
        published: &[
            (AZ_RECOVERY_TEMPLATE, "30"),
            (DEPENDENCY_VALIDATION_TEMPLATE, "30"),
            (MULTI_REGION_ISOLATION_TEMPLATE, "180"),
            (MULTI_REGION_RECOVERY_TEMPLATE, "30"),
        ],
    },
    PerTemplateFacet {
        case: "the wording each test describes its dependencies with",
        parameter: "dependencies",
        facet: "description",
        published: &[
            (
                DEPENDENCY_VALIDATION_TEMPLATE,
                "DNS domain names to block. Auto-populated from dependency discovery if \
                 enabled.",
            ),
            (
                MULTI_REGION_ISOLATION_TEMPLATE,
                "DNS domain names for cross-Region dependencies to block. Auto-populated from \
                 dependency discovery if enabled.",
            ),
            (
                MULTI_REGION_RECOVERY_TEMPLATE,
                "DNS domain names for critical dependencies. Defaults to 1 hard dependency if \
                 dependency discovery is enabled.",
            ),
        ],
    },
];

/// RULE: every facet of a published template's content is published PER TEMPLATE, so a
/// parameter NAME two templates both accept carries each template's own wording, own default
/// value and own value ceiling, and two templates are never served one another's content.
#[tokio::test]
async fn a_parameter_two_templates_publish_carries_each_template_s_own_facets() {
    let router = emulator();

    for row in PER_TEMPLATE_FACETS {
        let case = row.case;
        let mut seen: Vec<&str> = Vec::new();
        for (resource_id, published) in row.published {
            let arn = template_arn(&router, resource_id).await;
            let template = read_template(&router, case, &arn).await;
            let parameter = template["parameters"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|parameter| parameter["name"] == json!(row.parameter))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {resource_id} publishes no {:?} parameter, got {:?}",
                        row.parameter, template["parameters"]
                    )
                });
            // Compared as text, so one table spans the string facets and the numeric one.
            let reported = match &parameter[row.facet] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            assert_eq!(
                &reported, published,
                "case {case:?}: expected {resource_id} to publish {:?} {} {published:?}, got \
                 {parameter:?}",
                row.parameter, row.facet
            );
            seen.push(published);
        }
        // The bite of the rule: the templates do NOT all publish the same value, so no one
        // crate-wide row could serve them all.
        assert!(
            seen.iter().any(|value| value != &seen[0]),
            "case {case:?}: this facet is published per template, got {seen:?} for every one"
        );
    }

    let isolation = read_template(
        &router,
        "Multi-Region isolation",
        &template_arn(&router, MULTI_REGION_ISOLATION_TEMPLATE).await,
    )
    .await;
    let recovery = read_template(
        &router,
        "Multi-Region recovery",
        &template_arn(&router, MULTI_REGION_RECOVERY_TEMPLATE).await,
    )
    .await;
    assert_ne!(
        isolation["actions"], recovery["actions"],
        "the two Multi-Region templates run different fault actions, got {:?}",
        isolation["actions"]
    );
    assert_ne!(
        isolation["parameters"], recovery["parameters"],
        "the two Multi-Region templates accept different parameters, got {:?}",
        isolation["parameters"]
    );
}

/// One row of the knock-on table: the template a create configures, the parameter map it
/// states, and the refusal that map earns, or `None` for a create the service serves.
struct ConfigurationRow {
    case: &'static str,
    template: &'static str,
    parameters: Value,
    refusal: Option<String>,
}

/// The knock-on table: each published template's own schema is what a create is held to, so a
/// map naming the parameters THAT template publishes is served and a map naming a parameter
/// another template publishes is refused, listing the names this one accepts.
fn configuration_rows() -> Vec<ConfigurationRow> {
    vec![
        ConfigurationRow {
            case: "the Availability Zone the recovery template impairs",
            template: AZ_RECOVERY_TEMPLATE,
            parameters: json!({"availabilityZone": [AVAILABILITY_ZONE], "duration": ["20"]}),
            refusal: None,
        },
        ConfigurationRow {
            case: "the generic Region on the template that impairs a Zone",
            template: AZ_RECOVERY_TEMPLATE,
            parameters: json!({"region": [REGION]}),
            refusal: Some(
                "Unknown parameter provided. Valid parameters for this template: \
                 availabilityZone, duration."
                    .to_string(),
            ),
        },
        ConfigurationRow {
            case: "the two Regions the isolation template acts across",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            parameters: json!({
                "isolatedRegion": [REGION],
                "destinationRegion": [SECOND_REGION],
                "dependencies": ["payments.example.com"],
            }),
            refusal: None,
        },
        ConfigurationRow {
            case: "the Regions the recovery template impairs and recovers into",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            parameters: json!({
                "impairedRegion": [REGION],
                "recoveryRegion": [SECOND_REGION],
                "regionSwitchPlan": ["checkout-plan"],
            }),
            refusal: None,
        },
        ConfigurationRow {
            case: "the generic Region on the recovery template",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            parameters: json!({"region": [REGION]}),
            refusal: Some(
                "Unknown parameter provided. Valid parameters for this template: dependencies, \
                 duration, impairedRegion, recoveryRegion, regionSwitchPlan."
                    .to_string(),
            ),
        },
        ConfigurationRow {
            case: "the isolation template's Regions offered to the recovery template",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            parameters: json!({"isolatedRegion": [REGION], "destinationRegion": [SECOND_REGION]}),
            refusal: Some(
                "Unknown parameter provided. Valid parameters for this template: dependencies, \
                 duration, impairedRegion, recoveryRegion, regionSwitchPlan."
                    .to_string(),
            ),
        },
    ]
}

/// RULE: what a create may state is the configured template's OWN published schema, so a map
/// naming that template's parameters is served and a map naming a parameter it does not
/// publish is refused `ValidationException` listing the names it does accept.
#[tokio::test]
async fn a_create_is_held_to_the_schema_its_own_template_publishes() {
    let router = emulator();

    for (index, row) in configuration_rows().into_iter().enumerate() {
        let case = row.case;
        let arn = template_arn(&router, row.template).await;
        // A service every template can be configured on — a multi-AZ recovery-time objective
        // in force and resources in two Regions — and one per row, so "each service has one
        // test per template" cannot answer a row instead of its schema.
        let policy_arn = create_policy(
            &router,
            case,
            &format!("SchemaPolicy{index}"),
            &json!({"multiAz": {"rtoInMinutes": 15}}),
        )
        .await;
        let service_arn = create_service_in(
            &router,
            case,
            &format!("SchemaService{index}"),
            Some(&policy_arn),
            &[REGION, SECOND_REGION],
        )
        .await;

        let (status, answered) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": row.parameters,
            }),
        )
        .await;
        match row.refusal {
            None => {
                let created = test_of(case, status, &answered);
                assert_eq!(
                    created["parameters"], row.parameters,
                    "case {case:?}: expected the configuration to read back as supplied, got {:?}",
                    created["parameters"]
                );
            }
            Some(message) => {
                assert_refusal(case, status, &answered, 400, "ValidationException", &message);
            }
        }
    }
}

/// RULE: a template requires exactly the parameters its own published schema marks required,
/// so the smallest map that satisfies one template is refused for another that requires
/// different ones.
#[tokio::test]
async fn each_template_requires_the_parameters_of_its_own_capability() {
    let router = emulator();
    let policy_arn = create_policy(
        &router,
        "required parameters",
        "RequiredPolicy",
        &json!({"multiAz": {"rtoInMinutes": 15}}),
    )
    .await;

    for (index, row) in published_catalog().into_iter().enumerate() {
        let case = row.case;
        let arn = template_arn(&router, row.resource_id).await;
        let service_arn = create_service_in(
            &router,
            case,
            &format!("RequiredService{index}"),
            Some(&policy_arn),
            &[REGION, SECOND_REGION],
        )
        .await;

        // The map the template's own schema requires is served...
        let (status, answered) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": required_parameters(row.resource_id),
            }),
        )
        .await;
        test_of(case, status, &answered);

        // ...and the first parameter it requires is demanded of a create that states none,
        // read off the template's own schema rather than from this table.
        let first_required = row
            .parameters
            .iter()
            .find(|parameter| parameter.required)
            .map(|parameter| parameter.name)
            .unwrap_or_else(|| panic!("case {case:?}: every published template requires one"));
        let bare_service = create_service_in(
            &router,
            case,
            &format!("BareService{index}"),
            Some(&policy_arn),
            &[REGION, SECOND_REGION],
        )
        .await;
        let (status, answered) = create_test(
            &router,
            json!({"serviceArn": bare_service, "testTemplateArn": arn}),
        )
        .await;
        assert_refusal(
            case,
            status,
            &answered,
            400,
            "ValidationException",
            &format!("The '{first_required}' parameter is required."),
        );
    }
}

/// One row of the ceiling table: the template a create configures, how many dependency names
/// the configuration carries, and the ceiling that template publishes for them.
struct CeilingRow {
    case: &'static str,
    template: &'static str,
    values: usize,
    ceiling: usize,
}

/// The ceiling table: each published template's OWN `dependencies` ceiling, exercised AT the
/// published bound and one value past it — the same count a template with a higher ceiling
/// accepts is refused by the template that publishes a lower one.
///
/// SOURCE of the ceilings: the `maxValues` each template publishes, asserted against the served
/// schema in [`each_published_template_reports_the_content_it_publishes`].
const CEILING_ROWS: &[CeilingRow] = &[
    CeilingRow {
        case: "the dependency-validation ceiling, at the bound",
        template: DEPENDENCY_VALIDATION_TEMPLATE,
        values: 40,
        ceiling: 40,
    },
    CeilingRow {
        case: "the dependency-validation ceiling, one past the bound",
        template: DEPENDENCY_VALIDATION_TEMPLATE,
        values: 41,
        ceiling: 40,
    },
    CeilingRow {
        case: "the Multi-Region isolation ceiling, at the bound",
        template: MULTI_REGION_ISOLATION_TEMPLATE,
        values: 40,
        ceiling: 40,
    },
    CeilingRow {
        case: "the Multi-Region recovery ceiling, at the bound",
        template: MULTI_REGION_RECOVERY_TEMPLATE,
        values: 20,
        ceiling: 20,
    },
    CeilingRow {
        case: "a list the other templates accept, one past the recovery bound",
        template: MULTI_REGION_RECOVERY_TEMPLATE,
        values: 21,
        ceiling: 20,
    },
];

/// RULE: the `maxValues` a template publishes for a parameter is the ceiling THAT template's
/// own tests are held to, so a value list of a given length is served by a template that
/// publishes a ceiling for it and refused by one that publishes a lower one.
#[tokio::test]
async fn each_template_holds_a_value_list_to_its_own_published_ceiling() {
    let router = emulator();
    let policy_arn = create_policy(
        &router,
        "published ceilings",
        "CeilingPolicy",
        &json!({"multiAz": {"rtoInMinutes": 15}}),
    )
    .await;

    for (index, row) in CEILING_ROWS.iter().enumerate() {
        let case = row.case;
        let arn = template_arn(&router, row.template).await;
        let service_arn = create_service_in(
            &router,
            case,
            &format!("CeilingService{index}"),
            Some(&policy_arn),
            &[REGION, SECOND_REGION],
        )
        .await;

        let dependencies: Vec<String> = (0..row.values)
            .map(|which| format!("dependency{which}.example.com"))
            .collect();
        let mut parameters = required_parameters(row.template);
        parameters["dependencies"] = json!(dependencies);

        let (status, answered) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": parameters,
            }),
        )
        .await;
        if row.values <= row.ceiling {
            let created = test_of(case, status, &answered);
            assert_eq!(
                created["parameters"]["dependencies"],
                json!(dependencies),
                "case {case:?}: expected the configured dependencies to read back, got {:?}",
                created["parameters"]
            );
        } else {
            assert_refusal(
                case,
                status,
                &answered,
                400,
                "ValidationException",
                &format!(
                    "Parameter 'dependencies' exceeds maximum of {} values.",
                    row.ceiling
                ),
            );
        }
    }
}
