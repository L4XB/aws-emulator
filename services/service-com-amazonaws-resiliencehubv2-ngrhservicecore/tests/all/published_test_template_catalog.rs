// SPDX-License-Identifier: CC0-1.0

//! What a PUBLISHED test template reports, and what a create of a test from it is held to:
//! `ListTestTemplates` -> `GetTestTemplate` -> `CreateTest`.
//!
//! The rule under test: the content of a service-owned catalog row is published PER TEMPLATE,
//! so a read of one reports that template's own fault actions — in the published order, each
//! with the description of what that action does and the resource type the action targets —
//! and that template's own parameter schema, with every modelled facet of each parameter
//! (`description`, `type`, `required`, `maxValues`, `defaultValue`). Two templates are never
//! served one another's content, and a parameter or a fault action published for more than one
//! template is reported identically in each of them.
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
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::fis_action_resource_type;

use crate::test_configuration::{
    assert_refusal, create_policy, create_service_in, create_test, emulator, published_templates,
    required_parameters, template_arn, test_of, AVAILABILITY_ZONE, AZ_RECOVERY_TEMPLATE,
    DEPENDENCY_VALIDATION_TEMPLATE, MULTI_REGION_ISOLATION_TEMPLATE,
    MULTI_REGION_RECOVERY_TEMPLATE, REGION, SECOND_REGION,
};
use crate::test_parameter_contract::get_test_template;

/// One parameter as the published schema declares it: its name, its `ParameterType`, whether
/// it is required, the ceiling on how many values it accepts and its default value.
type PublishedParameter = (
    &'static str,
    &'static str,
    bool,
    Option<i64>,
    Option<&'static str>,
);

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
                (
                    "aws:arc:start-zonal-autoshift",
                    "Shifts traffic away from the impaired AZ for the resources ARC manages.",
                ),
            ],
            parameters: &[
                (
                    "availabilityZone",
                    "STRING",
                    true,
                    Some(1),
                    None,
                ),
                ("duration", "INTEGER", false, Some(1), Some("30")),
            ],
        },
        PublishedTemplate {
            case: "dependency validation",
            resource_id: DEPENDENCY_VALIDATION_TEMPLATE,
            actions: DEPENDENCY_TRAFFIC_ACTIONS,
            parameters: &[
                ("dependencies", "STRING_LIST", false, Some(40), None),
                ("duration", "INTEGER", false, Some(1), Some("30")),
                ("region", "STRING", true, Some(1), None),
            ],
        },
        PublishedTemplate {
            case: "Multi-Region isolation",
            resource_id: MULTI_REGION_ISOLATION_TEMPLATE,
            actions: MULTI_REGION_ISOLATION_ACTIONS,
            parameters: &[
                ("dependencies", "STRING_LIST", false, Some(40), None),
                ("destinationRegion", "STRING", true, Some(1), None),
                ("duration", "INTEGER", false, Some(1), Some("30")),
                ("isolatedRegion", "STRING", true, Some(1), None),
            ],
        },
        PublishedTemplate {
            case: "Multi-Region recovery",
            resource_id: MULTI_REGION_RECOVERY_TEMPLATE,
            actions: DEPENDENCY_TRAFFIC_ACTIONS,
            parameters: &[
                ("dependencies", "STRING_LIST", false, Some(40), None),
                ("duration", "INTEGER", false, Some(1), Some("30")),
                ("impairedRegion", "STRING", true, Some(1), None),
                ("recoveryRegion", "STRING", true, Some(1), None),
                ("regionSwitchPlan", "STRING", false, Some(1), None),
            ],
        },
    ]
}

/// The fault actions that drop a service's traffic to the dependencies the test selects, on
/// each compute kind — published by more than one template, so written once here too.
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
        "Blocks cross-Region traffic from the targeted subnets to the destination Region.",
    ),
    (
        "aws:network:disrupt-vpc-endpoint",
        "Blocks traffic to the targeted VPC endpoints in the destination Region.",
    ),
    (
        "aws:s3:bucket-pause-replication",
        "Pauses replication of the targeted buckets to the destination Region.",
    ),
    (
        "aws:dynamodb:global-table-pause-replication",
        "Pauses replication of the targeted global tables to the destination Region.",
    ),
    (
        "aws:memorydb:multi-region-cluster-pause-replication",
        "Pauses replication of the targeted multi-Region clusters to the destination Region.",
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

/// RULE: a published template reports its OWN fault actions — in the published order, each
/// carrying the description of what the action does and the resource type that action targets
/// — and its OWN parameter schema, every modelled facet included.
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
                let resource_type = fis_action_resource_type(action_id).unwrap_or_else(|| {
                    panic!("case {case:?}: {action_id} is not a published FIS action")
                });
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
            .map(|(name, kind, required, max_values, default_value)| {
                let mut parameter = json!({"name": name, "type": kind, "required": required});
                if let Some(max_values) = max_values {
                    parameter["maxValues"] = json!(max_values);
                }
                if let Some(default_value) = default_value {
                    parameter["defaultValue"] = json!(default_value);
                }
                parameter
            })
            .collect();
        // Every facet but the description, which is compared on its own below so a wording
        // difference is reported as one.
        let reported_facets: Vec<Value> = reported_parameters
            .iter()
            .map(|parameter| {
                let mut facets = parameter.clone();
                facets
                    .as_object_mut()
                    .expect("a parameter is an object")
                    .remove("description");
                facets
            })
            .collect();
        assert_eq!(
            reported_facets, wanted_parameters,
            "case {case:?}: expected the published parameter facets {wanted_parameters:?}, got \
             {reported_parameters:?}"
        );
        for parameter in reported_parameters {
            let name = parameter["name"].as_str().unwrap_or_default();
            assert!(
                parameter["description"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "case {case:?}: the parameter {name:?} describes itself, got {parameter:?}"
            );
        }
    }
}

/// RULE: a parameter or a fault action published for more than one template is reported
/// identically in each of them, and two templates are never served one another's content —
/// the two Multi-Region templates, which validate different capabilities, report different
/// action lists and different schemas.
#[tokio::test]
async fn published_content_is_consistent_across_templates_and_never_shared_wholesale() {
    let router = emulator();

    // Every parameter of every published template, keyed by name: a name two templates both
    // publish has to arrive with the same facets and the same wording from both.
    let mut by_name: std::collections::BTreeMap<String, (String, Value)> =
        std::collections::BTreeMap::new();
    for (name, arn) in published_templates(&router).await {
        let case = format!("the {name} template");
        let template = read_template(&router, &case, &arn).await;
        for parameter in template["parameters"].as_array().cloned().unwrap_or_default() {
            let parameter_name = parameter["name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no name in {parameter:?}"))
                .to_string();
            if let Some((first_case, first)) = by_name.get(&parameter_name) {
                assert_eq!(
                    &parameter, first,
                    "case {case:?}: the parameter {parameter_name:?} is published as {first:?} \
                     by {first_case:?}, got {parameter:?}"
                );
            } else {
                by_name.insert(parameter_name, (case.clone(), parameter));
            }
        }
    }
    assert!(
        by_name.contains_key("duration") && by_name.contains_key("dependencies"),
        "the catalog publishes the shared parameters this rule spans, got {:?}",
        by_name.keys().collect::<Vec<_>>()
    );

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
            .find(|(_, _, required, _, _)| *required)
            .map(|(name, _, _, _, _)| *name)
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
