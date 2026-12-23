// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_iot_awsiotservice::state::{
    evaluate_authorization, PolicyInEffect, SimulatedConnection, AUTH_DECISION_ALLOWED,
};

fn allowed(attached: bool, action: &str, suffix: &str) -> bool {
    let policy = PolicyInEffect {
        policy_name: "device".into(),
        policy_arn: "arn:aws:iot:us-east-1:000000000000:policy/device".into(),
        document: r#"{"Version":"2012-10-17","Statement":[
            {"Action":"iot:Connect","Effect":"Allow","Resource":"arn:aws:iot:us-east-1:000000000000:client/${iot:Connection.Thing.ThingName}","Condition":{"Bool":{"iot:Connection.Thing.IsAttached":true}}},
            {"Action":"iot:Publish","Effect":"Allow","Resource":"arn:aws:iot:us-east-1:000000000000:topic/meters/${iot:Connection.Thing.ThingName}/status"}
        ]}"#.into(),
    };
    let resource = format!("arn:aws:iot:us-east-1:000000000000:{suffix}");
    let context = SimulatedConnection::for_device("north", attached);
    let response = evaluate_authorization(&[policy], Some(action), &[resource], &context);
    response.decision == AUTH_DECISION_ALLOWED && response.missing_context_values.is_empty()
}

#[test]
fn the_thing_variable_requires_an_attachment() {
    assert!(allowed(true, "iot:Connect", "client/north"));
    assert!(!allowed(false, "iot:Connect", "client/north"));
    assert!(!allowed(true, "iot:Connect", "client/south"));
    assert!(!allowed(false, "iot:Publish", "topic/meters/north/status"));
}

#[test]
fn action_and_target_are_evaluated_independently() {
    assert!(allowed(true, "iot:Publish", "topic/meters/north/status"));
    assert!(!allowed(true, "iot:Publish", "topic/meters/south/status"));
    assert!(!allowed(true, "iot:Receive", "topic/meters/north/status"));
    assert!(!allowed(
        true,
        "iot:Subscribe",
        "topicfilter/meters/north/status"
    ));
}
