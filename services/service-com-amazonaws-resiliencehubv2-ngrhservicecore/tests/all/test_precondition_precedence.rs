// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `CreateTest` earns when the service cannot exercise the configured
//! template AND the request's own configuration is incomplete.
//!
//! RULE under test: **a create is graded against the configured template in one order — the
//! state the template requires OF THE SERVICE first, the contract it holds the REQUEST to
//! second — so a service that could never exercise the template is told THAT, whatever its
//! `parameters` map states or leaves out, and the template's parameter contract decides only
//! once the service satisfies the precondition.**
//!
//! Why it matters: the two refusals ask the caller for different things. A caller told that a
//! parameter is missing supplies it and calls again, which can never succeed while the
//! service has resources in one Region or no recovery-time objective in force; a caller told
//! what the template needs of the service adds the Region or the objective and is then served.
//!
//! The rows differ along what the rule generalises over: which precondition applies (Regions
//! for both Multi-Region templates, a multi-AZ recovery-time objective for the Availability
//! Zone template, none at all for dependency validation), the FORM the incomplete
//! configuration takes (no `parameters` member at all, the empty map, a map carrying only the
//! optional span, a map carrying one of the two required keys, a map carrying a key the
//! template does not declare), and whether the service satisfies the precondition — so the
//! same incomplete map earns the parameter refusal once it does.

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::{
    MULTI_AZ_RTO_REQUIRED_MESSAGE, MULTI_REGION_RESOURCES_REQUIRED_MESSAGE,
};

use crate::test_configuration::{
    assert_refusal, create_policy, create_service_in, create_test, emulator, list_tests,
    required_parameters, template_arn, test_of, AVAILABILITY_ZONE, AZ_RECOVERY_TEMPLATE,
    DEPENDENCY_VALIDATION_TEMPLATE, MULTI_REGION_ISOLATION_TEMPLATE,
    MULTI_REGION_RECOVERY_TEMPLATE, REGION, SECOND_REGION,
};

/// One row: the template configured, the service it is configured on, the `parameters` member
/// the create states, and the sentence the create is refused with.
struct PrecedenceRow {
    case: &'static str,
    /// The catalog id of the template the row configures.
    template: &'static str,
    /// The policy targets to create and attach, or `None` for a service with no policy.
    targets: Option<Value>,
    /// The Regions the service's resources are configured in.
    regions: &'static [&'static str],
    /// The `parameters` member the create states, or `None` for a request that states none.
    parameters: Option<Value>,
    /// The sentence the create is refused with, or `None` for a create the service serves.
    refusal: Option<&'static str>,
}

/// The parameter-contract sentences the rows below expect once the precondition is satisfied,
/// as `crate::state::parameter_rejection` words them for a required parameter a create leaves
/// out: the parameter named, and nothing else varying.
const DESTINATION_REGION_REQUIRED: &str = "The 'destinationRegion' parameter is required.";
/// See [`DESTINATION_REGION_REQUIRED`].
const AVAILABILITY_ZONE_REQUIRED: &str = "The 'availabilityZone' parameter is required.";
/// See [`DESTINATION_REGION_REQUIRED`].
const REGION_REQUIRED: &str = "The 'region' parameter is required.";

fn precedence_rows() -> Vec<PrecedenceRow> {
    vec![
        PrecedenceRow {
            case: "Multi-Region isolation on a single-Region service, no parameters member",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: None,
            refusal: Some(MULTI_REGION_RESOURCES_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "Multi-Region isolation on a single-Region service, the empty map",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: Some(json!({})),
            refusal: Some(MULTI_REGION_RESOURCES_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "Multi-Region isolation on a single-Region service, only the isolated Region",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: Some(json!({"isolatedRegion": [REGION]})),
            refusal: Some(MULTI_REGION_RESOURCES_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "Multi-Region isolation on a single-Region service, an undeclared key",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: Some(json!({"availabilityZone": [AVAILABILITY_ZONE]})),
            refusal: Some(MULTI_REGION_RESOURCES_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "Multi-Region recovery on a single-Region service, one of the two Regions",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: Some(json!({"impairedRegion": [REGION], "duration": ["20"]})),
            refusal: Some(MULTI_REGION_RESOURCES_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "AZ recovery with no multi-AZ RTO in force, no parameters member",
            template: AZ_RECOVERY_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: None,
            refusal: Some(MULTI_AZ_RTO_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "AZ recovery with no multi-AZ RTO in force, only the optional span",
            template: AZ_RECOVERY_TEMPLATE,
            targets: Some(json!({"multiAz": {"rpoInMinutes": 5}})),
            regions: &[REGION],
            parameters: Some(json!({"duration": ["20"]})),
            refusal: Some(MULTI_AZ_RTO_REQUIRED_MESSAGE),
        },
        PrecedenceRow {
            case: "the same empty map once the service has resources in two Regions",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION, SECOND_REGION],
            parameters: Some(json!({})),
            refusal: Some(DESTINATION_REGION_REQUIRED),
        },
        PrecedenceRow {
            case: "the same absent map once the multi-AZ RTO is in force",
            template: AZ_RECOVERY_TEMPLATE,
            targets: Some(json!({"multiAz": {"rtoInMinutes": 15}})),
            regions: &[REGION],
            parameters: None,
            refusal: Some(AVAILABILITY_ZONE_REQUIRED),
        },
        PrecedenceRow {
            case: "a template that requires nothing of the service, with no parameters member",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            targets: None,
            regions: &[REGION],
            parameters: None,
            refusal: Some(REGION_REQUIRED),
        },
        PrecedenceRow {
            case: "the control: both the precondition and the parameter contract satisfied",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            targets: None,
            regions: &[REGION, SECOND_REGION],
            parameters: Some(required_parameters(MULTI_REGION_ISOLATION_TEMPLATE)),
            refusal: None,
        },
    ]
}

/// RULE: the state the template requires of the SERVICE is refused before the contract it
/// holds the REQUEST to, and a refused create stores nothing.
#[tokio::test]
async fn the_services_precondition_is_refused_before_the_parameter_contract() {
    let router = emulator();

    for (index, row) in precedence_rows().into_iter().enumerate() {
        let case = row.case;
        let arn = template_arn(&router, row.template).await;
        let policy_arn = match row.targets.as_ref() {
            Some(targets) => {
                Some(create_policy(&router, case, &format!("Precedence{index}Policy"), targets).await)
            }
            None => None,
        };
        // One service per row, so no row is refused for a test an earlier row left behind.
        let service_arn = create_service_in(
            &router,
            case,
            &format!("Precedence{index}"),
            policy_arn.as_deref(),
            row.regions,
        )
        .await;

        let mut body = json!({"serviceArn": service_arn, "testTemplateArn": arn});
        if let Some(parameters) = row.parameters.as_ref() {
            body["parameters"] = parameters.clone();
        }
        let (status, answered) = create_test(&router, body).await;

        match row.refusal {
            Some(message) => {
                assert_refusal(case, status, &answered, 400, "ValidationException", message);
                assert!(
                    list_tests(&router, case, &service_arn).await.is_empty(),
                    "case {case:?}: a refused create must store nothing, got {:?}",
                    list_tests(&router, case, &service_arn).await
                );
            }
            None => {
                let test = test_of(case, status, &answered);
                assert_eq!(
                    test["serviceArn"].as_str(),
                    Some(service_arn.as_str()),
                    "case {case:?}: expected the test to belong to {service_arn}, got {test:?}"
                );
            }
        }
    }
}
