// SPDX-License-Identifier: CC0-1.0

//! The pairing of a channel's MediaPackage OUTPUTS with the DESTINATION they are
//! delivered to, end to end over the restJson1 wire.
//!
//! Rule: an output may only ask the packager for behaviour the destination it is
//! delivered to supports. A `Destinations` entry's `MediaPackageSettings` names
//! its channel either in the MediaPackage V2 form (`ChannelGroup`/`ChannelName`
//! and the two members beside them, each "Only use if you are sending CMAF
//! Ingest output to a CMAF ingest endpoint on a MediaPackage channel that uses
//! MediaPackage v2") or in the V1 form (`ChannelId`, "ID of the channel in
//! MediaPackage"), and `MediaPackageOutputSettings$MediaPackageV2DestinationSettings`
//! is "Optional settings for MediaPackage V2 destinations" — so an output that
//! carries those settings while the output group's destination names a V1
//! channel describes an output nothing could deliver. Both channel writes refuse
//! it with their modelled `UnprocessableEntityException` (422), naming the output
//! group and the output at fault, and store nothing.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value. A
//! state the clock owes is waited for by POLLING the read that reports it, never
//! by sleeping for a span.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::MEDIA_PACKAGE_V2_OUTPUT_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::described_once_in;
use crate::support::{channel_encoder_settings, stored_channel_member};
use crate::wire::{call, error_code, error_message, medialive};

/// The sentence AWS refuses this pairing with, spelled here as the recorded
/// answer words it, so the WORDING is pinned by this suite and not by the
/// implementation's own constant (which the assertion below holds to it).
const PAIRING_SENTENCE: &str =
    "MediaPackage V2 output settings cannot be used with a MediaPackage V1 destination.";

/// The `OutputUsage` values the model declares (`smithy_query(query="shape",
/// shape="OutputUsage")`: MULTIVIEW_EQUAL_SIZE_VIEW, MULTIVIEW_PRIMARY_VIEW,
/// MULTIVIEW_SECONDARY_VIEW) — "List of usage tags declaring how this
/// MediaPackage V2 output is used".
const OUTPUT_USAGE: [&str; 3] = [
    "MULTIVIEW_EQUAL_SIZE_VIEW",
    "MULTIVIEW_PRIMARY_VIEW",
    "MULTIVIEW_SECONDARY_VIEW",
];

/// What one output of an output group asks the packager for.
#[derive(Clone, Copy, Debug)]
enum Asks {
    /// `MediaPackageOutputSettings.MediaPackageV2DestinationSettings` carrying
    /// the named `OutputUsage` — settings only a MediaPackage V2 destination
    /// serves.
    MediaPackageV2(&'static str),
    /// MediaPackage output settings that ask for no V2 behaviour at all.
    MediaPackage,
    /// No output settings of any family.
    Nothing,
}

impl Asks {
    /// The output's `OutputSettings` as the wire spells them.
    fn output_settings(self) -> Value {
        match self {
            Self::MediaPackageV2(usage) => json!({
                "mediaPackageOutputSettings": {
                    "mediaPackageV2DestinationSettings": { "outputUsage": [usage] },
                },
            }),
            Self::MediaPackage => json!({ "mediaPackageOutputSettings": {} }),
            Self::Nothing => json!({}),
        }
    }
}

/// The `MediaPackageSettings` of a destination naming its channel in the
/// MediaPackage V1 form: `ChannelId` is "ID of the channel in MediaPackage".
fn v1_destination(channel_id: &str) -> Value {
    json!([{ "channelId": channel_id }])
}

/// The same in the MediaPackage V2 form: the channel group and the channel name
/// a MediaPackage v2 channel is addressed by.
fn v2_destination(channel_group: &str, channel_name: &str) -> Value {
    json!([{ "channelGroup": channel_group, "channelName": channel_name }])
}

/// One MediaPackage output group delivering to the destination `reference`
/// names, whose outputs ask for what `outputs` says.
fn media_package_group(index: usize, reference: &str, outputs: &[Asks]) -> Value {
    json!({
        "name": format!("group-{index}"),
        "outputGroupSettings": {
            "mediaPackageGroupSettings": { "destination": { "destinationRefId": reference } },
        },
        "outputs": outputs
            .iter()
            .enumerate()
            .map(|(position, asks)| json!({
                "outputName": format!("output-{position}"),
                "outputSettings": asks.output_settings(),
            }))
            .collect::<Vec<Value>>(),
    })
}

/// One `Destinations` list, each entry an id and the MediaPackage settings that
/// say which packager channel it delivers to.
fn destinations(entries: &[(&str, Value)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(id, settings)| json!({ "id": id, "mediaPackageSettings": settings }))
            .collect(),
    )
}

/// The `EncoderSettings` of a channel whose output groups are `groups`, each
/// given as the destination it references and what each of its outputs asks for.
fn encoder_settings(groups: &[(&str, Vec<Asks>)]) -> Value {
    let mut settings = channel_encoder_settings();
    settings["outputGroups"] = Value::Array(
        groups
            .iter()
            .enumerate()
            .map(|(index, (reference, outputs))| media_package_group(index, reference, outputs))
            .collect(),
    );
    settings
}

/// The `CreateChannel` body of a channel with those destinations and those
/// output groups. [`create_channel`] routes it through the shared channel-body
/// helper, which supplies the input attachment every channel ingests through, so
/// a row says only what ITS rule is about.
fn channel_body(name: &str, entries: &[(&str, Value)], groups: &[(&str, Vec<Asks>)]) -> Value {
    json!({
        "name": name,
        "channelClass": "SINGLE_PIPELINE",
        "destinations": destinations(entries),
        "encoderSettings": encoder_settings(groups),
    })
}

/// `CreateChannel` with `body`, resolved into a configuration this service can
/// run — a channel ingests through the inputs it attaches, so the shared helper
/// puts an input behind the attachment every create needs
/// ([`crate::support::resolved_channel_body`]) and leaves the destinations and
/// the encoder settings the row declares exactly as they are.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let body = crate::support::resolved_channel_body(router, body).await;
    call(router, "POST", "/prod/channels", Some(body)).await
}

/// Every channel this account holds, as `ListChannels` reports them.
async fn listed_channels(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let (status, body) = call(router, "GET", "/prod/channels", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListChannels: expected 200, got {status}: {body}"
    );
    body["channels"].as_array().cloned().unwrap_or_default()
}

/// The element path an output's `OutputSettings` is reported at — the request's
/// own output-group and output index path — and the message that names it.
fn element_path(group: usize, output: usize) -> String {
    format!("outputGroups[{group}].outputs[{output}].outputSettings")
}

/// The whole `message` the refusal carries: the element path, then what to fix.
fn refusal_message(group: usize, output: usize) -> String {
    format!("{} {PAIRING_SENTENCE}", element_path(group, output))
}

/// Assert that `response` is the modelled 422 naming the output at
/// (`group`, `output`).
fn assert_refused(case: &str, status: u16, response: &Value, group: usize, output: usize) {
    assert_eq!(
        status, 422,
        "case {case:?}: expected the pairing to be refused with 422, got {status}: {response}"
    );
    assert_eq!(
        error_code(status, response),
        "UnprocessableEntityException",
        "case {case:?}: expected the modelled UnprocessableEntityException, got {response}"
    );
    assert_eq!(
        error_message(response),
        refusal_message(group, output),
        "case {case:?}: expected the message {:?}, got {:?}",
        refusal_message(group, output),
        error_message(response)
    );
    assert_eq!(
        response["validationErrors"],
        json!([{
            "elementPath": element_path(group, output),
            "errorMessage": PAIRING_SENTENCE,
        }]),
        "case {case:?}: expected one validation error naming the output settings, got {:?}",
        response["validationErrors"]
    );
}

/// One row of the refused table: the destinations, the output groups over them,
/// and the output the refusal must name.
struct Refused {
    case: &'static str,
    entries: Vec<(&'static str, Value)>,
    groups: Vec<(&'static str, Vec<Asks>)>,
    /// The output group and the output the refusal names.
    at: (usize, usize),
}

/// Rule: `CreateChannel` refuses an output that carries MediaPackage V2
/// destination settings while its output group delivers to a destination naming
/// a MediaPackage V1 channel — 422 `UnprocessableEntityException`, whose message
/// and whose one `ValidationErrors` entry name the output group and the output
/// at fault — and creates no channel.
///
/// The rows differ along what the rule generalises over: WHERE the offending
/// output sits (which output group, which output of it), how many entries the V1
/// destination carries, which `OutputUsage` the output asks for, and whether
/// another group of the same channel delivers to a V2 destination perfectly
/// legally.
#[tokio::test]
async fn media_package_v2_output_settings_over_a_v1_destination_are_refused() {
    // The sentence the service carries is the sentence AWS words this refusal
    // with, which this suite spells out rather than reads off the service.
    assert_eq!(
        MEDIA_PACKAGE_V2_OUTPUT_MESSAGE, PAIRING_SENTENCE,
        "the refusal must carry the sentence AWS words it with, got {MEDIA_PACKAGE_V2_OUTPUT_MESSAGE:?}"
    );
    let table: [Refused; 5] = [
        Refused {
            case: "one group, one output",
            entries: vec![("pkg", v1_destination("v1-channel"))],
            groups: vec![("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])])],
            at: (0, 0),
        },
        Refused {
            case: "the second output of the group",
            entries: vec![("pkg", v1_destination("v1-channel"))],
            groups: vec![(
                "pkg",
                vec![Asks::MediaPackage, Asks::MediaPackageV2(OUTPUT_USAGE[1])],
            )],
            at: (0, 1),
        },
        Refused {
            case: "the second output group, behind a lawful v2 one",
            entries: vec![
                ("pkg-v2", v2_destination("group", "channel")),
                ("pkg-v1", v1_destination("v1-channel")),
            ],
            groups: vec![
                ("pkg-v2", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])]),
                ("pkg-v1", vec![Asks::MediaPackageV2(OUTPUT_USAGE[2])]),
            ],
            at: (1, 0),
        },
        Refused {
            case: "a v1 destination carrying two entries",
            entries: vec![(
                "pkg",
                json!([{ "channelId": "v1-channel" }, { "channelId": "v1-standby" }]),
            )],
            groups: vec![("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])])],
            at: (0, 0),
        },
        Refused {
            case: "the third output of the third group",
            entries: vec![
                ("pkg-a", v2_destination("group", "a")),
                ("pkg-b", v2_destination("group", "b")),
                ("pkg-c", v1_destination("v1-channel")),
            ],
            groups: vec![
                ("pkg-a", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])]),
                ("pkg-b", vec![Asks::Nothing]),
                (
                    "pkg-c",
                    vec![
                        Asks::Nothing,
                        Asks::MediaPackage,
                        Asks::MediaPackageV2(OUTPUT_USAGE[1]),
                    ],
                ),
            ],
            at: (2, 2),
        },
    ];

    for row in table {
        let case = row.case;
        let router = medialive();
        let (status, response) = create_channel(
            &router,
            channel_body("multiview", &row.entries, &row.groups),
        )
        .await;
        let (group, output) = row.at;
        assert_refused(case, status, &response, group, output);

        // Nothing was stored for the refusal: the account holds no channel.
        let listed = listed_channels(&router, case).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the refused create to store nothing, got {listed:?}"
        );
    }
}

/// One row of the accepted table: the destinations, and the output groups over
/// them that the packager can serve.
struct Served {
    case: &'static str,
    entries: Vec<(&'static str, Value)>,
    groups: Vec<(&'static str, Vec<Asks>)>,
}

/// Rule (the other side of the same rule): a pairing the packager CAN serve is
/// accepted and stored as submitted — V2 output settings over a destination
/// naming a MediaPackage V2 channel, and a V1 destination whose outputs ask for
/// no V2 behaviour.
///
/// The rows differ along the destination form, which members of the V2 form the
/// destination names, and what the outputs ask for.
#[tokio::test]
async fn a_pairing_the_packager_can_serve_is_accepted() {
    // The rows are the pairings the packager serves.
    let table: [Served; 5] = [
        Served {
            case: "a v2 destination named by group and name",
            entries: vec![("pkg", v2_destination("group", "channel"))],
            groups: vec![("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])])],
        },
        Served {
            case: "a v2 destination that also names its endpoint and region",
            entries: vec![(
                "pkg",
                json!([{
                    "channelGroup": "group",
                    "channelName": "channel",
                    "channelEndpointId": "endpoint-1",
                    "mediaPackageRegionName": "us-west-2",
                }]),
            )],
            groups: vec![("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[2])])],
        },
        Served {
            case: "a v1 destination whose outputs ask for no v2 behaviour",
            entries: vec![("pkg", v1_destination("v1-channel"))],
            groups: vec![("pkg", vec![Asks::MediaPackage, Asks::Nothing])],
        },
        Served {
            case: "a v1 destination whose group declares no output at all",
            entries: vec![("pkg", v1_destination("v1-channel"))],
            groups: vec![("pkg", Vec::new())],
        },
        Served {
            case: "a v1 group beside a v2 group asking for v2 behaviour",
            entries: vec![
                ("pkg-v1", v1_destination("v1-channel")),
                ("pkg-v2", v2_destination("group", "channel")),
            ],
            groups: vec![
                ("pkg-v1", vec![Asks::MediaPackage]),
                ("pkg-v2", vec![Asks::MediaPackageV2(OUTPUT_USAGE[1])]),
            ],
        },
    ];

    for row in table {
        let case = row.case;
        let router = medialive();
        let body = channel_body("multiview", &row.entries, &row.groups);
        let (status, created) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the pairing to be accepted, got {status}: {created}"
        );
        let id = created["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // Read back through DescribeChannel once the clock has settled the
        // created channel: what was accepted is what is stored.
        let described = described_once_in(&router, case, &id, "IDLE").await;
        assert_eq!(
            described["destinations"],
            stored_channel_member("destinations", &body["destinations"]),
            "case {case:?}: expected the destinations to be stored as submitted, got {:?}",
            described["destinations"]
        );
        assert_eq!(
            described["encoderSettings"],
            stored_channel_member("encoderSettings", &body["encoderSettings"]),
            "case {case:?}: expected the output groups to be stored as submitted, got {:?}",
            described["encoderSettings"]
        );
    }
}

/// Rule (the same rule, through the other writers): every operation that
/// rewrites a channel's destinations or its outputs refuses a request that would
/// leave the channel's V2 outputs delivering to a destination naming a
/// MediaPackage V1 channel, and the channel keeps what it had.
///
/// The rows span the writers and which member each rewrites: `UpdateChannel`
/// rewriting the destinations under outputs the channel already has,
/// `UpdateChannel` rewriting the outputs over a destination it already has, and
/// `UpdateChannelClass`, which carries `Destinations` beside the class.
#[tokio::test]
async fn updating_a_channel_into_the_refused_pairing_is_refused() {
    /// Which write a row drives the refused pairing through.
    #[derive(Clone, Copy, Debug)]
    enum Rewrite {
        /// `UpdateChannel` naming `Destinations`.
        Destinations,
        /// `UpdateChannel` naming `EncoderSettings`.
        Outputs,
        /// `UpdateChannelClass`, whose request carries `Destinations` beside the
        /// class it writes.
        ClassDestinations,
    }

    let table: [(&str, Rewrite); 3] = [
        (
            "the destinations rewritten under the v2 outputs",
            Rewrite::Destinations,
        ),
        (
            "the outputs rewritten over a v1 destination",
            Rewrite::Outputs,
        ),
        (
            "the destinations carried by a class change",
            Rewrite::ClassDestinations,
        ),
    ];

    for (case, rewrite) in table {
        let router = medialive();
        // The channel starts from the pairing the packager serves, and the row's
        // write is what would leave it unservable.
        let entries: Vec<(&str, Value)> = match rewrite {
            Rewrite::Outputs => vec![("pkg", v1_destination("v1-channel"))],
            _ => vec![("pkg", v2_destination("group", "channel"))],
        };
        let groups: Vec<(&str, Vec<Asks>)> = match rewrite {
            Rewrite::Outputs => vec![("pkg", vec![Asks::MediaPackage])],
            _ => vec![("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])])],
        };
        let body = channel_body("multiview", &entries, &groups);
        let (status, created) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel: expected 201, got {status}: {created}"
        );
        let id = created["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // A write of the configuration is accepted from a channel that has
        // settled.
        let before = described_once_in(&router, case, &id, "IDLE").await;

        let v1 = destinations(&[("pkg", v1_destination("v1-channel"))]);
        let (uri, patch) = match rewrite {
            Rewrite::Destinations => (
                format!("/prod/channels/{id}"),
                json!({ "destinations": v1 }),
            ),
            Rewrite::Outputs => (
                format!("/prod/channels/{id}"),
                json!({
                    "encoderSettings":
                        encoder_settings(&[("pkg", vec![Asks::MediaPackageV2(OUTPUT_USAGE[0])])]),
                }),
            ),
            Rewrite::ClassDestinations => (
                format!("/prod/channels/{id}/channelClass"),
                json!({ "channelClass": "STANDARD", "destinations": v1 }),
            ),
        };
        let (status, refusal) = call(&router, "PUT", &uri, Some(patch)).await;
        assert_refused(case, status, &refusal, 0, 0);

        // The refused write stored nothing: the channel reads back exactly as it
        // did.
        let after = described_once_in(&router, case, &id, "IDLE").await;
        assert_eq!(
            after["destinations"], before["destinations"],
            "case {case:?}: expected the refused write to leave the destinations alone, got {:?}",
            after["destinations"]
        );
        assert_eq!(
            after["encoderSettings"], before["encoderSettings"],
            "case {case:?}: expected the refused write to leave the outputs alone, got {:?}",
            after["encoderSettings"]
        );
        assert_eq!(
            after["channelClass"], before["channelClass"],
            "case {case:?}: expected the refused write to leave the class alone, got {:?}",
            after["channelClass"]
        );
    }
}
