// SPDX-License-Identifier: CC0-1.0

//! A delayed restart is an EC2 operation with its own grant and elapsed time.
use service_com_amazonaws_fis_faultinjectionsimulator::{
    ops::types::{ExperimentTemplateAction, ExperimentTemplateTarget},
    state::{
        action_permissions::permission_failure, actions_refusal, run_plan, RESTART_DELAY,
        STOP_INSTANCES,
    },
};
use std::collections::HashMap;
use std::time::Duration;

const ONE: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-00000000000000001";

fn actions(delay: Option<&str>) -> HashMap<String, ExperimentTemplateAction> {
    let stop = ExperimentTemplateAction {
        action_id: Some(STOP_INSTANCES.into()),
        parameters: delay.map(|value| HashMap::from([(RESTART_DELAY.into(), value.into())])),
        targets: Some(HashMap::from([("Instances".into(), "Guests".into())])),
        ..Default::default()
    };
    HashMap::from([("Drill".into(), stop)])
}

fn targets(arns: Vec<String>) -> HashMap<String, ExperimentTemplateTarget> {
    let guests = ExperimentTemplateTarget {
        resource_type: Some("aws:ec2:instance".into()),
        selection_mode: Some("ALL".into()),
        resource_arns: Some(arns),
        ..Default::default()
    };
    HashMap::from([("Guests".into(), guests)])
}

#[test]
fn bounds_and_elapsed_clock_follow_the_restart_parameter() {
    let target = targets(vec![ONE.into()]);
    for (value, seconds) in [("PT1M", 60), ("PT7M", 420), ("PT12H", 43_200)] {
        let map = actions(Some(value));
        assert!(actions_refusal(&map, &target).is_none());
        assert_eq!(run_plan(&map, None).0, Duration::from_secs(seconds));
    }
    for value in ["PT59S", "PT12H1M", "two"] {
        assert!(actions_refusal(&actions(Some(value)), &target).is_some());
    }
    assert!(actions_refusal(&actions(None), &target).is_none());
}

#[test]
fn a_stop_only_grant_cannot_schedule_a_restart() {
    let doc = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"ec2:StopInstances","Resource":"{ONE}"}},{{"Effect":"Allow","Action":"ec2:DescribeInstances","Resource":"*"}}]}}"#
    );
    let grants = [doc];
    let target = targets(vec![ONE.into()]);
    let denied =
        |delay| permission_failure("role", &actions(delay), &target, "experiment", &grants);
    assert!(denied(None).is_none());
    assert!(denied(Some("PT3M")).is_some());
}

#[test]
fn a_grant_for_one_guest_does_not_cover_the_next() {
    let doc = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":["ec2:StartInstances","ec2:StopInstances"],"Resource":"{ONE}"}},{{"Effect":"Allow","Action":"ec2:DescribeInstances","Resource":"*"}}]}}"#
    );
    let grants = [doc];
    let plan = actions(Some("PT3M"));
    let denied = |arns| permission_failure("role", &plan, &targets(arns), "experiment", &grants);
    assert!(denied(vec![ONE.into()]).is_none());
    assert!(denied(vec![ONE.into(), ONE.replace("00001", "00002")]).is_some());
}
