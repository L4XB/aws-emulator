// SPDX-License-Identifier: CC0-1.0

//! What a deployment group's ON-PREMISES tag selector is refused with when one of its
//! filters carries a `Type` the model does not hold, driven over the wire.
//!
//! RULE: a filter under either form of that selector is a `TagFilter`, whose `Type` is a
//! modelled value set (`smithy_query(query="shape",shape="TagFilterType")`: KEY_ONLY |
//! VALUE_ONLY | KEY_AND_VALUE), and a filter outside it is a tag CodeDeploy cannot read —
//! `InvalidTagException` (HTTP 400, "The tag was specified in an invalid format"), the error
//! both operations taking the selector bind for exactly that, carrying no sentence of its own
//! — and nothing of the request is written: the group a create names is not created and the
//! group an update names keeps what it had.
//!
//! The harness is `codedeploy_lifecycle`'s, the one every suite of this target drives the
//! service through.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The service role every group below is created with; nothing here resolves it.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The group name every case uses.
const GROUP: &str = "dg";

/// One tag filter carrying `tag_type`, in the shape a client sends one.
fn filter(tag_type: &str) -> Value {
    json!({"Key": "Rack", "Value": "seven", "Type": tag_type})
}

/// The flat `onPremisesInstanceTagFilters` form of a selector holding `filters`.
fn flat(filters: Vec<Value>) -> Value {
    json!({"onPremisesInstanceTagFilters": filters})
}

/// The grouped `onPremisesTagSet` form of the same filters, as one tag group.
fn grouped(filters: Vec<Value>) -> Value {
    json!({"onPremisesTagSet": {"onPremisesTagSetList": [filters]}})
}

/// Create the application every case's group belongs to.
async fn given_application(emulator: &Emulator, application: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
}

/// A `CreateDeploymentGroup` request for `application` carrying `selector`.
fn create_request(application: &str, selector: &Value) -> Value {
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": GROUP,
        "serviceRoleArn": SERVICE_ROLE,
    });
    for (member, value) in selector.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    request
}

/// RULE: see the module docs — a `Type` outside `TagFilterType` is `InvalidTagException`,
/// under either form of the selector and on either operation that takes it, and no deployment
/// group is created for it.
#[tokio::test]
async fn an_on_premises_tag_filter_type_outside_the_enum_is_an_invalid_tag() {
    // Rows differ along what the rule generalises over: which FORM the selector travels in,
    // WHERE in the list the off-enum filter sits, and WHICH value outside the set it carries —
    // a member of the EC2 twin's prose, a member of the set in the wrong case, a value naming
    // nothing of it, and the empty value.
    let rows: &[(&str, Value)] = &[
        ("the flat list, one filter", flat(vec![filter("VALUE")])),
        (
            "the flat list, the off-enum filter after a good one",
            flat(vec![filter("KEY_AND_VALUE"), filter("VALUE_AND_KEY")]),
        ),
        (
            "the flat list, a member of the set in the wrong case",
            flat(vec![filter("key_only")]),
        ),
        ("the flat list, the empty value", flat(vec![filter("")])),
        ("the grouped set, one filter", grouped(vec![filter("VALUE")])),
        (
            "the grouped set, the off-enum filter after a good one",
            grouped(vec![filter("VALUE_ONLY"), filter("ANY")]),
        ),
        (
            "the grouped set, a member of the set in the wrong case",
            grouped(vec![filter("value_only")]),
        ),
    ];

    for (index, (case, selector)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let application = format!("tag-type-app-{index}");
        given_application(&emulator, &application).await;

        let (status, body) = emulator
            .call(
                "CreateDeploymentGroup",
                create_request(&application, selector),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidTagException"),
            "case {case:?}: expected the tag refusal, got {status} with {body:?}"
        );
        // The error carries no sentence of its own for this refusal, so what a client reads
        // is the code: the constraint validator's clause about a member path is not
        // CodeDeploy's wording for it.
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            "",
            "case {case:?}: expected no message beside the code, got {body:?}"
        );
        // And nothing was written: the group the refused request named does not exist.
        let (status, read) = emulator
            .call(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": GROUP}),
            )
            .await;
        assert_eq!(
            (status, error_code(&read).as_str()),
            (400, "DeploymentGroupDoesNotExistException"),
            "case {case:?}: expected no group to have been created, got {status} with {read:?}"
        );
        assert_eq!(
            read["message"].as_str(),
            Some(format!("No Deployment Group found for name: {GROUP}").as_str()),
            "case {case:?}: expected the sentence naming the group, got {read:?}"
        );

        // The same selector on the UPDATE of a group that exists is the same refusal, and
        // the group keeps the selector it was created with.
        let kept = flat(vec![filter("KEY_AND_VALUE")]);
        emulator
            .ok(
                "CreateDeploymentGroup",
                create_request(&application, &kept),
            )
            .await;
        let mut update = json!({
            "applicationName": application,
            "currentDeploymentGroupName": GROUP,
        });
        for (member, value) in selector.as_object().cloned().unwrap_or_default() {
            update[member] = value;
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", update).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidTagException"),
            "case {case:?} on the update: expected the tag refusal, got {status} with {body:?}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            "",
            "case {case:?} on the update: expected no message beside the code, got {body:?}"
        );
        let read = emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": GROUP}),
            )
            .await;
        assert_eq!(
            read["deploymentGroupInfo"]["onPremisesInstanceTagFilters"],
            json!([filter("KEY_AND_VALUE")]),
            "case {case:?}: expected the group to keep its own selector, got {:?}",
            read["deploymentGroupInfo"]
        );
    }
}

/// RULE: the same selector whose every filter IS a member of the set is accepted, so the
/// refusal above is about the value and not about the member carrying it.
#[tokio::test]
async fn a_tag_filter_type_the_model_holds_is_taken() {
    let emulator = Emulator::new();
    // Rows span the whole value set, in both forms the selector travels in.
    let rows: &[(&str, &str)] = &[
        ("key only", "KEY_ONLY"),
        ("value only", "VALUE_ONLY"),
        ("key and value", "KEY_AND_VALUE"),
    ];
    for (case, tag_type) in rows {
        for (form, selector) in [
            ("the flat list", flat(vec![filter(tag_type)])),
            ("the grouped set", grouped(vec![filter(tag_type)])),
        ] {
            let application = format!("tag-ok-{tag_type}-{}", form.replace(' ', "-"));
            given_application(&emulator, &application).await;
            let created = emulator
                .ok(
                    "CreateDeploymentGroup",
                    create_request(&application, &selector),
                )
                .await;
            assert!(
                created["deploymentGroupId"].as_str().is_some_and(|id| !id.is_empty()),
                "case {case:?} in {form}: expected the group to be created, got {created:?}"
            );
        }
    }
}
