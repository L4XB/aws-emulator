// SPDX-License-Identifier: CC0-1.0

//! WHICH writers of a campaign the shared configuration-state gate judges, and which it
//! leaves alone — one table holding both kinds to the same rule, driven end to end.
//!
//! A campaign in a state the lifecycle moves nothing out of takes no further
//! configuration change, and the one place that rule lives is this service's store
//! (`configurable_campaign`, which asks `CampaignState::accepts_configuration_change`).
//! Whether a given writer of a campaign is judged by that gate is a fact of the writer's
//! OWN model: an operation refuses a terminal campaign with
//! `InvalidCampaignStateException` exactly where its model declares that error, and a
//! writer whose model declares only `ConflictException` and `ResourceNotFoundException`
//! resolves its campaign without the gate and writes in every state the store holds one
//! in.
//!
//! Each row below carries that declaration as data, and every row is driven in every
//! state the API reaches — the two terminal ones among them reached two ways, one written
//! by a lifecycle call and one by the clock alone — so one table answers both halves:
//! the gated writers are refused with one status, one code, one reported state and one
//! sentence while writing nothing, and the ungated ones are served and their write is
//! read back through `DescribeCampaign`.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    CampaignState, ConfigurationRejected,
};

use super::common::{
    call, campaign_state, create_campaign_with, describe_campaign, drive_lifecycle, error_code,
    error_message, instant, router, two_channel_config,
};

/// One writer of a campaign: the request the model binds it to, whether that operation's
/// own model declares `InvalidCampaignStateException`, and what a served call leaves
/// behind.
struct Writer {
    operation: &'static str,
    method: &'static str,
    suffix: &'static str,
    /// The request body, built for the case tagged `tag` — which is what keeps a
    /// renamed campaign's new name unique inside its instance.
    body: fn(&str) -> Value,
    /// Whether this operation's own model declares `InvalidCampaignStateException`
    /// beside `ConflictException` and `ResourceNotFoundException` (source:
    /// `smithy_query(query="operation", operation="<this operation>")` over this crate's
    /// smithy-model, its `errors` list), and so whether the shared gate judges it.
    declares_invalid_state: bool,
    /// The member of the `DescribeCampaign` projection this call writes.
    member: &'static str,
    /// What that member must carry once the call has been served.
    written: fn(&str) -> Value,
}

/// The telephony block on its own: what the campaign is left configured for once the SMS
/// block has been removed.
fn telephony_only() -> Value {
    let mut config = two_channel_config();
    let blocks = config
        .as_object_mut()
        .expect("a channel-subtype config is an object");
    blocks.remove("sms");
    config
}

/// [`two_channel_config`] dialling a contact flow of its own, so a served replacement of
/// the config the campaign was created with is visible as a changed value rather than as
/// the value that was already there.
fn two_channel_config_on_another_flow() -> Value {
    let mut config = two_channel_config();
    config["telephony"]["defaultOutboundConfig"]["connectContactFlowId"] = json!("flow-0002");
    config
}

/// The configuration every case's campaign is created carrying, so each writer below has
/// something to replace or to remove, and a write that slipped past a refusal would show
/// in `DescribeCampaign`.
fn created_configuration() -> Value {
    json!({
        "channelSubtypeConfig": two_channel_config(),
        "source": {
            "customerProfilesSegmentArn":
                "arn:aws:profile:us-west-2:000000000000:segment/as-created"
        },
        "connectCampaignFlowArn":
            "arn:aws:connect:us-west-2:000000000000:instance/i-0/flow/f-0",
        "communicationLimitsOverride": {"allChannelSubtypes": {
            "communicationLimitsList": [
                {"maxCountPerRecipient": 1, "frequency": 1, "unit": "DAY"}
            ]
        }},
    })
}

/// A writer from each side of the one rule, differing along what the rule generalises
/// over: which member of the record the call writes, whether the write replaces a value
/// or removes one, the method and binding it arrives by, and whether its own model
/// declares the state error.
///
/// The gated three are the configuration writers the store's enumeration names; the
/// ungated three are the writers of a campaign whose model declares no
/// `InvalidCampaignStateException` — the rename and both channel-subtype-config
/// operations.
fn writers() -> Vec<Writer> {
    vec![
        Writer {
            operation: "UpdateCampaignSource",
            method: "POST",
            suffix: "/source",
            body: |tag| json!({"source": {"customerProfilesSegmentArn": segment_arn(tag)}}),
            declares_invalid_state: true,
            member: "source",
            written: |tag| json!({"customerProfilesSegmentArn": segment_arn(tag)}),
        },
        Writer {
            operation: "UpdateCampaignFlowAssociation",
            method: "POST",
            suffix: "/flow",
            body: |tag| json!({"connectCampaignFlowArn": flow_arn(tag)}),
            declares_invalid_state: true,
            member: "connectCampaignFlowArn",
            written: |tag| json!(flow_arn(tag)),
        },
        Writer {
            operation: "DeleteCampaignCommunicationLimits",
            method: "DELETE",
            suffix: "/communication-limits?config=ALL_CHANNEL_SUBTYPES",
            body: |_| Value::Null,
            declares_invalid_state: true,
            member: "communicationLimitsOverride",
            // Every member of the structure is optional, so a campaign configured for
            // nothing carries no member at all.
            written: |_| Value::Null,
        },
        Writer {
            operation: "UpdateCampaignName",
            method: "POST",
            suffix: "/name",
            body: |tag| json!({"name": renamed(tag)}),
            declares_invalid_state: false,
            member: "name",
            written: |tag| json!(renamed(tag)),
        },
        Writer {
            operation: "UpdateCampaignChannelSubtypeConfig",
            method: "POST",
            suffix: "/channel-subtype-config",
            body: |_| json!({"channelSubtypeConfig": two_channel_config_on_another_flow()}),
            declares_invalid_state: false,
            member: "channelSubtypeConfig",
            written: |_| two_channel_config_on_another_flow(),
        },
        Writer {
            operation: "DeleteCampaignChannelSubtypeConfig",
            method: "DELETE",
            // The campaign keeps its telephony block, so this removal is not the one that
            // would leave it configured for no channel at all.
            suffix: "/channel-subtype-config?channelSubtype=SMS",
            body: |_| Value::Null,
            declares_invalid_state: false,
            member: "channelSubtypeConfig",
            written: |_| telephony_only(),
        },
    ]
}

/// The customer-profiles segment ARN the case tagged `tag` sources its campaign from.
fn segment_arn(tag: &str) -> String {
    format!("arn:aws:profile:us-west-2:000000000000:segment/{tag}")
}

/// The campaign-flow ARN the case tagged `tag` associates its campaign with.
fn flow_arn(tag: &str) -> String {
    format!("arn:aws:connect:us-west-2:000000000000:instance/i-1/flow/{tag}")
}

/// The name the case tagged `tag` renames its campaign to: unique in the instance, which
/// is what a rename needs to be.
fn renamed(tag: &str) -> String {
    format!("gate-membership-renamed-{tag}")
}

/// A state a case drives a campaign to, and how it gets there.
struct Reached {
    state: CampaignState,
    /// The run window the campaign is created with, as offsets in seconds from now; a
    /// CLOSED window is how a case reaches the state the clock owns rather than one a
    /// call wrote.
    window: Option<(f64, f64)>,
    setup: &'static [&'static str],
}

/// Every state of the model's `CampaignState` catalog a call in this slice reaches: the
/// three the lifecycle can still move a campaign out of, and the two it moves nothing out
/// of — one of those written by a lifecycle call and one by the clock alone, so the rule
/// is read the same whoever left the campaign where it is. `Failed` is the one catalog
/// value no call reaches.
fn reached() -> Vec<Reached> {
    vec![
        Reached {
            state: CampaignState::Initialized,
            window: None,
            setup: &[],
        },
        Reached {
            state: CampaignState::Running,
            window: None,
            setup: &["start"],
        },
        Reached {
            state: CampaignState::Paused,
            window: None,
            setup: &["start", "pause"],
        },
        Reached {
            state: CampaignState::Stopped,
            window: None,
            setup: &["start", "stop"],
        },
        Reached {
            state: CampaignState::Completed,
            window: Some((-7_200.0, -3_600.0)),
            setup: &["start"],
        },
    ]
}

/// The shared gate refuses a terminal campaign from exactly the writers whose own model
/// declares `InvalidCampaignStateException`, and the writers whose model does not declare
/// it write in every state the store holds a campaign in.
#[tokio::test]
async fn the_configuration_state_gate_covers_exactly_the_writers_whose_model_declares_it() {
    let region = "us-west-2";
    let instance = "configuration-gate-membership";
    let router = router();
    // What the drive actually OBSERVED, so neither half of the comparison can be empty:
    // a gated writer refused in a terminal state, and an ungated one served in one.
    let mut refused: Vec<String> = Vec::new();
    let mut served_while_terminal: Vec<String> = Vec::new();

    for (index, row) in reached().iter().enumerate() {
        for writer in writers() {
            let state = row.state;
            let case = format!("{} on a {} campaign", writer.operation, state.as_wire());
            let tag = format!("{}-{index}", writer.operation.to_ascii_lowercase());
            let mut created = created_configuration();
            if let Some((start, end)) = row.window {
                created["schedule"] = json!({"startTime": instant(start), "endTime": instant(end)});
            }
            let id = create_campaign_with(
                &router,
                region,
                instance,
                &format!("gate-membership-{tag}"),
                created,
            )
            .await;
            drive_lifecycle(&router, region, &id, row.setup, &case).await;
            let reported = campaign_state(&router, region, &id, &case).await;
            assert_eq!(
                reported,
                state.as_wire(),
                "case {case:?}: expected the setup to leave the campaign at {:?}, got \
                 {reported:?}",
                state.as_wire()
            );

            let before = describe_campaign(&router, region, &id, &case).await;
            let (status, body) = call(
                &router,
                region,
                writer.method,
                &format!("/v2/campaigns/{id}{}", writer.suffix),
                &(writer.body)(&tag),
            )
            .await;
            let after = describe_campaign(&router, region, &id, &case).await;

            if state.is_terminal() && writer.declares_invalid_state {
                assert_eq!(
                    status, 409,
                    "case {case:?}: a gated writer takes no change in a terminal state, got \
                     {status} {body}"
                );
                assert!(
                    error_code(&body).ends_with("InvalidCampaignStateException"),
                    "case {case:?}: expected InvalidCampaignStateException, got {}",
                    error_code(&body)
                );
                assert_eq!(
                    body["state"].as_str(),
                    Some(state.as_wire()),
                    "case {case:?}: expected the refusal to report {:?}, got {:?}",
                    state.as_wire(),
                    body["state"]
                );
                // The sentence as TEXT, so a change of wording is a failure here, and the
                // store layer's own statement of it beside that, so the two cannot drift.
                let expected = format!(
                    "A campaign in state {} cannot be reconfigured",
                    state.as_wire()
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    error_message(&body)
                );
                assert_eq!(
                    ConfigurationRejected::NotConfigurable { state }.message(),
                    expected,
                    "case {case:?}: expected the store to word the refusal {expected:?}, got \
                     {:?}",
                    ConfigurationRejected::NotConfigurable { state }.message()
                );
                assert_eq!(
                    after, before,
                    "case {case:?}: a refusal must write nothing, got {after}"
                );
                refused.push(case.clone());
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the write to be served, got {status} {body}"
                );
                let expected = (writer.written)(&tag);
                assert_eq!(
                    after[writer.member],
                    expected,
                    "case {case:?}: expected {} to carry {expected}, got {}",
                    writer.member,
                    after[writer.member]
                );
                let moved = campaign_state(&router, region, &id, &case).await;
                assert_eq!(
                    moved, reported,
                    "case {case:?}: a write moves no lifecycle, expected {reported:?}, got \
                     {moved:?}"
                );
                if state.is_terminal() {
                    served_while_terminal.push(case.clone());
                }
            }
        }
    }

    // Both halves were really exercised: a table that had drifted to one kind would
    // otherwise satisfy every assertion above by never reaching the other.
    assert!(
        !refused.is_empty(),
        "case \"the drive\": expected a gated writer to be refused in a terminal state, got none"
    );
    for operation in [
        "UpdateCampaignChannelSubtypeConfig",
        "DeleteCampaignChannelSubtypeConfig",
        "UpdateCampaignName",
    ] {
        assert!(
            served_while_terminal
                .iter()
                .any(|case| case.starts_with(operation)),
            "case {operation:?}: expected it to be served on a terminal campaign, got \
             {served_while_terminal:?}"
        );
    }
}
