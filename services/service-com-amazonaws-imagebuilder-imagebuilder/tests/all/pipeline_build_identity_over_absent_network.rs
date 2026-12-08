// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what SEVERAL pipelines sharing one image recipe report when the
//! infrastructure configuration their builds reference names network resources Amazon EC2 does
//! not hold.
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers), with the emulator's own
//! Amazon EC2 mounted beside imagebuilder on one engine, exactly the way the assembled
//! emulator runs them — so every security group and subnet a case names is one EC2 itself
//! answers for.
//!
//! The rules under test:
//!
//! * an infrastructure configuration's `securityGroupIds` are "the security group IDs to
//!   associate with the instance used to customize your Amazon EC2 AMI" and its `subnetId`
//!   "the subnet ID in which to place the instance used to customize your Amazon EC2 AMI"
//!   (`smithy_query(query="shape",shape="InfrastructureConfiguration")`): both are EC2's
//!   resources, resolved when a build launches that instance. So EVERY build version of a
//!   recipe whose configuration names a network EC2 does not hold ends `FAILED` — `ImageState`'s
//!   `status` "ends in the `AVAILABLE`, `FAILED`, or `CANCELLED` state" — reporting the reason
//!   EC2 gave, the stage the failure occurred in (`failureContext` being set "only when the
//!   image status is FAILED") and no AMI, WHICHEVER of the pipelines sharing that recipe
//!   started it; a build over a network EC2 holds ends `AVAILABLE` with the AMI it produced.
//! * how a build ENDED changes nothing about its identity or about the bookkeeping of the
//!   pipeline that started it: the build version ARN is derived from the RECIPE
//!   (`image/<recipe-name>/<version>/<build-number>`, "Image Builder automatically assigns the
//!   build number to the fourth node"), the build number counts up across every pipeline
//!   sharing that recipe, `ListImagePipelineImages` reports only the build versions the named
//!   pipeline's own runs created, and `GetImagePipeline` reports the date of that run as its
//!   `dateLastRun`.
//!
//! The rows span what those rules generalise over: which part of the network the configuration
//! names is absent (a security group, a subnet) against a configuration naming a network EC2
//! holds, and the recipe name and version the build versions derive their ARN from. Each row
//! drives TWO pipelines over its one recipe, so the rules are asserted for a build that is not
//! the first of its recipe and for a pipeline that is not the one that started it.
//!
//! The harness is the sibling suite [`super::image_build_lifecycle`]'s: one emulator with EC2
//! beside imagebuilder, one signed call, and one reader of an answer — borrowed rather than
//! kept a second time.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::image_build_lifecycle::{
    assert_ok, call, create_component, create_configuration, create_pipeline, create_recipe,
    emulator, encode, held_ami_id, held_security_group_id, held_subnet_id, image_status,
    output_amis, poll_for_end_status, start_pipeline, text, ABSENT_SECURITY_GROUP, ABSENT_SUBNET,
    AVAILABLE_STATUS, FAILED_STATUS, IN_FLIGHT_STATUSES,
};

/// The Region every case signs for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The ARN the `build`th build version of the recipe `recipe` at `version` carries in
/// [`REGION`]: the recipe's own name and assigned version, with the build number as the fourth
/// node (`smithy_query(query="doc",shape="Image",member="version")`).
fn build_version_arn(recipe: &str, version: &str, build: u64) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image/{recipe}/{version}/{build}")
}

/// The build version ARNs `ListImagePipelineImages` reports for `pipeline`, in the order it
/// carried them.
async fn pipeline_image_arns(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
) -> Vec<String> {
    let body = json!({ "imagePipelineArn": pipeline });
    let (status, answer) = call(router, "POST", "/ListImagePipelineImages", Some(&body)).await;
    let answer = assert_ok(case, status, answer);
    answer
        .get("imageSummaryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an imageSummaryList in {answer}"))
        .iter()
        .map(|entry| text(case, entry, "arn"))
        .collect()
}

/// The `dateLastRun` the pipeline `pipeline` reports, or `None` while it reports none.
async fn pipeline_date_last_run(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
) -> Option<String> {
    let uri = format!("/GetImagePipeline?imagePipelineArn={}", encode(pipeline));
    let (status, answer) = call(router, "GET", &uri, None).await;
    let answer = assert_ok(case, status, answer);
    answer
        .get("imagePipeline")
        .and_then(|pipeline| pipeline.get("dateLastRun"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// One row: a recipe, the network the configuration its builds reference names, and the end
/// state every build version of it reaches.
struct Row<'row> {
    /// What this row is.
    case: &'row str,
    /// The recipe name the build versions derive their ARN from.
    recipe: &'row str,
    /// The recipe's semantic version, which that ARN's third node carries.
    version: &'row str,
    /// "The security group IDs to associate with the instance used to customize your Amazon
    /// EC2 AMI", as the configuration names them.
    security_group_ids: Vec<String>,
    /// "The subnet ID in which to place the instance", when the configuration names one.
    subnet_id: Option<String>,
    /// The status every build version of this recipe ends in.
    expected: &'row str,
    /// The reference EC2 could not resolve, which a failed build's reason names.
    unresolved: Option<&'row str>,
}

/// RULE: the network an infrastructure configuration names is Amazon EC2's, resolved when a
/// build launches the instance it customizes — so every build version of a recipe whose
/// configuration names a security group or a subnet EC2 does not hold ends FAILED, reporting
/// what EC2 answered, the stage it failed in and no AMI, whichever pipeline sharing that recipe
/// started it; and however the build ended, its ARN still derives from the recipe with the
/// build number counting up across those pipelines, each pipeline still lists only its own
/// build version, and each still reports the date of the run it started.
#[tokio::test]
async fn every_pipeline_over_one_recipe_fails_its_build_over_a_network_ec2_does_not_hold() {
    let router = emulator();
    let parent_image = held_ami_id(&router).await;
    let group = held_security_group_id(&router).await;
    let subnet = held_subnet_id(&router).await;
    let component = create_component(&router, "shared-recipe-component").await;

    let rows = vec![
        Row {
            case: "a security group id no group of the Region has",
            recipe: "shared-absent-group",
            version: "1.0.0",
            security_group_ids: vec![ABSENT_SECURITY_GROUP.to_string()],
            subnet_id: None,
            expected: FAILED_STATUS,
            unresolved: Some(ABSENT_SECURITY_GROUP),
        },
        Row {
            case: "a subnet id no subnet of the Region has",
            recipe: "shared-absent-subnet",
            version: "2.3.4",
            security_group_ids: vec![group.clone()],
            subnet_id: Some(ABSENT_SUBNET.to_string()),
            expected: FAILED_STATUS,
            unresolved: Some(ABSENT_SUBNET),
        },
        Row {
            case: "a network EC2 holds",
            recipe: "shared-held-network",
            version: "4.5.6",
            security_group_ids: vec![group.clone()],
            subnet_id: Some(subnet.clone()),
            expected: AVAILABLE_STATUS,
            unresolved: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let recipe = create_recipe(
            &router,
            row.recipe,
            row.version,
            &parent_image,
            &component,
        )
        .await;
        let security_group_ids: Vec<&str> = row
            .security_group_ids
            .iter()
            .map(String::as_str)
            .collect();
        let configuration = create_configuration(
            &router,
            row.recipe,
            &security_group_ids,
            row.subnet_id.as_deref(),
        )
        .await;

        // Two pipelines over the SAME recipe and the same configuration, started in turn: the
        // second build is not the first of its recipe, and neither pipeline is the only one
        // that could have started it.
        let first = create_pipeline(
            &router,
            &format!("{}-first", row.recipe),
            &recipe,
            &configuration,
            None,
        )
        .await;
        let second = create_pipeline(
            &router,
            &format!("{}-second", row.recipe),
            &recipe,
            &configuration,
            None,
        )
        .await;

        let mut builds = Vec::new();
        for (ordinal, pipeline) in [&first, &second].into_iter().enumerate() {
            let build =
                start_pipeline(&router, pipeline, &format!("start-{}-{ordinal}", row.recipe))
                    .await;
            let number = u64::try_from(ordinal).expect("a small build number") + 1;
            let expected_arn = build_version_arn(row.recipe, row.version, number);
            assert_eq!(
                build, expected_arn,
                "case {case:?}: expected the build version {expected_arn:?} for the \
                 pipeline's run, got {build:?}"
            );
            builds.push((pipeline.clone(), build));
        }

        for (pipeline, build) in &builds {
            let settled = poll_for_end_status(&router, case, build).await;
            let status = image_status(case, &settled);
            assert_eq!(
                status,
                row.expected,
                "case {case:?}: expected the build {build} to end {:?}, got {settled}",
                row.expected
            );

            let state = settled
                .get("state")
                .unwrap_or_else(|| panic!("case {case:?}: expected a state in {settled}"));
            match row.unresolved {
                // A build that could not launch its instance says why, naming the reference
                // EC2 could not resolve, carries the stage the failure occurred in, and
                // registered no AMI.
                Some(unresolved) => {
                    let reason = text(case, state, "reason");
                    assert!(
                        reason.contains(unresolved),
                        "case {case:?}: expected the reason of {build} to name \
                         {unresolved:?}, got {reason:?}"
                    );
                    let context = state.get("failureContext").unwrap_or_else(|| {
                        panic!("case {case:?}: expected a failureContext in {state}")
                    });
                    let stage = text(case, context, "imageStatus");
                    assert!(
                        IN_FLIGHT_STATUSES.contains(&stage.as_str()),
                        "case {case:?}: expected a stage of a running build for {build}, \
                         got {stage:?}"
                    );
                    assert_eq!(
                        output_amis(&settled),
                        Some(Vec::new()),
                        "case {case:?}: expected {build} to have produced no AMI, got \
                         {settled}"
                    );
                }
                // A build nothing failed reports no failure at all, and the AMI it
                // registered.
                None => {
                    assert!(
                        state.get("reason").is_none() && state.get("failureContext").is_none(),
                        "case {case:?}: expected no failure reported for {build}, got {state}"
                    );
                    let amis = output_amis(&settled).unwrap_or_default();
                    assert_eq!(
                        amis.len(),
                        1,
                        "case {case:?}: expected the one AMI {build} produced, got {settled}"
                    );
                }
            }

            // However the build ended, the pipeline that started it lists that build version
            // and no other, and reports the date of that run as its last.
            let listed = pipeline_image_arns(&router, case, pipeline).await;
            assert_eq!(
                listed,
                vec![build.clone()],
                "case {case:?}: expected the pipeline {pipeline} to list only {build}, got \
                 {listed:?}"
            );
            let date_created = text(case, &settled, "dateCreated");
            let date_last_run = pipeline_date_last_run(&router, case, pipeline).await;
            assert_eq!(
                date_last_run.as_deref(),
                Some(date_created.as_str()),
                "case {case:?}: expected the pipeline {pipeline} to report the date of \
                 {build} as its last run, got {date_last_run:?}"
            );
        }
    }
}
