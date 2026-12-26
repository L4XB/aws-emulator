// SPDX-License-Identifier: CC0-1.0

//! The MediaLive attachment lifecycle — who holds whom, and what that makes
//! impossible — end to end over the restJson1 wire.
//!
//! Three rules, each asserted over a table that spans what it generalises over:
//!
//! * an input is attached to at most ONE channel at a time, whatever it ingests
//!   through (`Input$AttachedChannels` is "A list of channel IDs that that input
//!   is attached to (currently an input can only be attached to one channel)"),
//!   so a channel write whose `InputAttachments` names an input another channel
//!   already attaches is refused with the operation's modelled
//!   `ConflictException` (409) carrying `inputId=<id> is already attached`, and
//!   nothing is written — and the request refused that way is accepted,
//!   unchanged, once the channel holding that input has been deleted;
//! * an input security group is not deleted while inputs still use it
//!   (`InputSecurityGroup$Inputs` is "The list of inputs currently using this
//!   Input Security Group"), so `DeleteInputSecurityGroup` is refused with 409
//!   while that list is not empty;
//! * deleting the channel that holds an input DETACHES it, so the ordinary
//!   teardown order — channel, then input, then security group — completes: the
//!   input's delete is accepted with `DELETING` and an empty `AttachedChannels`,
//!   the clock settles it into the terminal `DELETED` with its ingest endpoints
//!   released, and the group that admitted it goes back to `IDLE` and can then
//!   be deleted;
//! * every leg of that sequence is answered out of the state the call that
//!   preceded it left behind, so none of them waits on the clock: the release
//!   is owed by the ACCEPTANCE of the channel's delete, so from the instant
//!   `DeleteChannel` returns the input reports an empty `AttachedChannels`, the
//!   create refused for that input is accepted, and the input's own delete is no
//!   longer refused — whether or not the clock has carried the holder on into
//!   the terminal `DELETED`.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//! A state the clock owes is waited for by POLLING the read that reports it,
//! never by sleeping for a span.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    input_already_attached_message, input_security_group_in_use_message,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{channel_encoder_settings, resolved_input_body, stored_channel_member};
use crate::wire::{call, error_code, error_message, medialive, Medialive, ACCOUNT};

/// How long a poll waits for a state the clock owes before giving up. Generous
/// on purpose: the span itself is the service's, and nothing here asserts on how
/// fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// `CreateInput`, with the resources its configuration names put in the account
/// first (`crate::support`), answering the created input.
async fn create_input(router: &Medialive, case: &str, body: Value) -> Value {
    let body = resolved_input_body(router, body).await;
    let (status, response) = call(router, "POST", "/prod/inputs", Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateInput: expected 201, got {status}: {response}"
    );
    response["input"].clone()
}

/// `CreateChannel` with `body`, answering the status and the response.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/prod/channels", Some(body)).await
}

/// `DescribeInput` on `id`, which must answer 200.
async fn describe_input(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, described) = call(router, "GET", &format!("/prod/inputs/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInput({id}): expected 200, got {status}: {described}"
    );
    described
}

/// `DescribeInputSecurityGroup` on `id`, which must answer 200.
async fn describe_group(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, described) = call(
        router,
        "GET",
        &format!("/prod/inputSecurityGroups/{id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInputSecurityGroup({id}): expected 200, got {status}: {described}"
    );
    described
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

/// The input `id`, read back once its `State` is `expected`.
///
/// A poll, not a sleep: the state is one the clock owes, so the test looks again
/// until the condition holds or [`POLL_DEADLINE`] passes.
async fn input_in_state(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    expected: &str,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < POLL_DEADLINE {
        last = describe_input(router, case, id).await;
        if last["state"] == json!(expected) {
            return last;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: input {id} never reached {expected:?}, last read {last}");
}

/// The channel `id`, read back once its `State` is `expected`, for the same
/// reason as [`input_in_state`].
///
/// The settled channel is HANDED BACK, so a caller that also asserts on what the
/// settled record reports reads it out of the poll's own last response rather
/// than describing the channel a second time.
async fn channel_in_state(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    expected: &str,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < POLL_DEADLINE {
        let (status, described) = call(router, "GET", &format!("/prod/channels/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChannel({id}): expected 200, got {status}: {described}"
        );
        if described["state"] == json!(expected) {
            return described;
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: channel {id} never reached {expected:?}, last read {last}");
}

/// One `InputAttachments` entry naming `input_id`.
fn attachment(name: &str, input_id: &str) -> Value {
    json!({ "inputAttachmentName": name, "inputId": input_id })
}

/// The `CreateInput` body of an input of `input_type`, with the per-type ingest
/// list that type needs. The types span the ingest families
/// (`smithy_query(query="shape", shape="InputType")`): pulled-from source URLs,
/// pushed-to destinations, and a MediaConnect flow.
fn input_body(name: &str, input_type: &str) -> Value {
    let mut body = json!({ "name": name, "type": input_type });
    match input_type {
        "RTMP_PUSH" => {
            body["destinations"] = json!([{ "streamName": "live/a" }, { "streamName": "live/b" }]);
        }
        "MEDIACONNECT" => {
            body["mediaConnectFlows"] = json!([
                { "flowArn": "arn:aws:mediaconnect:us-west-2:000000000000:flow:1:a" },
            ]);
            body["roleArn"] = json!("arn:aws:iam::000000000000:role/MediaLiveAccessRole");
        }
        // Every other type in this suite is a pulled-from one, whose redundant
        // pair of source URLs `crate::support` supplies.
        _ => {}
    }
    body
}

/// One row of the double-booking table: the input's type, how many attachments
/// the holding channel gives it, and where in the second channel's attachment
/// list the held input sits.
struct DoubleBooking {
    case: &'static str,
    input_type: &'static str,
    /// How many `InputAttachments` entries the FIRST channel names the input in.
    held_by: usize,
    /// The position the SECOND channel's list names the held input at — the
    /// entries before it name a free input of the same account.
    position: usize,
    /// Whether the holding channel is left in the transient state its create
    /// started it in, or polled into `IDLE` first.
    settle_holder: bool,
}

/// Rule: an input is attached to at most one channel at a time, so
/// `CreateChannel` refuses a request whose `InputAttachments` names an input
/// another channel already attaches — 409 `ConflictException` carrying
/// `inputId=<id> is already attached` — and creates no channel.
///
/// The rows differ along what the rule generalises over: the ingest family the
/// input belongs to (source URLs this service pulls from, an endpoint an
/// upstream system pushes to, a MediaConnect flow — the rule is about the
/// attachment, not about how the stream arrives), how many attachments the
/// holder gives it, where in the refused request's list the held input sits, and
/// whether the holder has settled out of the state its create started it in.
#[tokio::test]
async fn attaching_an_input_another_channel_holds_is_refused() {
    let table: [DoubleBooking; 8] = [
        DoubleBooking {
            case: "url pull held by one attachment",
            input_type: "URL_PULL",
            held_by: 1,
            position: 0,
            settle_holder: true,
        },
        DoubleBooking {
            case: "ts file held behind a free input",
            input_type: "TS_FILE",
            held_by: 1,
            position: 2,
            settle_holder: true,
        },
        DoubleBooking {
            case: "rtmp push held by one attachment",
            input_type: "RTMP_PUSH",
            held_by: 1,
            position: 0,
            settle_holder: true,
        },
        DoubleBooking {
            case: "mp4 file held twice by its channel",
            input_type: "MP4_FILE",
            held_by: 2,
            position: 0,
            settle_holder: false,
        },
        DoubleBooking {
            case: "mediaconnect held by one attachment",
            input_type: "MEDIACONNECT",
            held_by: 1,
            position: 0,
            settle_holder: true,
        },
        DoubleBooking {
            case: "mediaconnect held twice by its channel",
            input_type: "MEDIACONNECT",
            held_by: 2,
            position: 0,
            settle_holder: true,
        },
        DoubleBooking {
            case: "the held input behind a free one",
            input_type: "RTMP_PUSH",
            held_by: 1,
            position: 1,
            settle_holder: true,
        },
        DoubleBooking {
            case: "the holder still in its transient state",
            input_type: "MEDIACONNECT",
            held_by: 1,
            position: 0,
            settle_holder: false,
        },
    ];

    for row in table {
        let case = row.case;
        let router = medialive();
        let held = create_input(&router, case, input_body("held", row.input_type)).await;
        let held_id = held["id"].as_str().unwrap_or_default().to_string();

        let holder_attachments: Vec<Value> = (0..row.held_by)
            .map(|slot| attachment(&format!("slot-{slot}"), &held_id))
            .collect();
        let (status, holder) = create_channel(
            &router,
            json!({
                "name": "holder",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": holder_attachments,
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"holder\": expected 201, got {status}: {holder}"
        );
        let holder_id = holder["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if row.settle_holder {
            channel_in_state(&router, case, &holder_id, "IDLE").await;
        }

        // The second request names free inputs of this account up to the
        // position the held one sits at, so the refusal is about the held entry
        // and not about the list's shape.
        let mut attachments: Vec<Value> = Vec::new();
        for slot in 0..row.position {
            let free = create_input(
                &router,
                case,
                input_body(&format!("free-{slot}"), "TS_FILE"),
            )
            .await;
            attachments.push(attachment(
                &format!("free-{slot}"),
                free["id"].as_str().unwrap_or_default(),
            ));
        }
        attachments.push(attachment("double-booked", &held_id));

        let before = listed_channels(&router, case).await.len();
        let (status, refusal) = create_channel(
            &router,
            json!({
                "name": "second",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": attachments,
            }),
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the double booking to be refused with 409, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_already_attached_message(&held_id),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_already_attached_message(&held_id),
            error_message(&refusal)
        );

        // Nothing was written for the refusal: no channel was created and the
        // input is still held by exactly the one channel that held it.
        let after = listed_channels(&router, case).await;
        assert_eq!(
            after.len(),
            before,
            "case {case:?}: expected the refused create to store nothing, got {after:?}"
        );
        let read = describe_input(&router, case, &held_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([holder_id]),
            "case {case:?}: expected the input to stay attached to its one channel, got {:?}",
            read["attachedChannels"]
        );
        assert_eq!(
            read["state"],
            json!("ATTACHED"),
            "case {case:?}: expected the input to stay ATTACHED, got {:?}",
            read["state"]
        );
    }
}

/// Rule (the whole sequence the one-holder rule implies): a `CreateChannel`
/// refused because its `InputAttachments` names an input another channel holds
/// is accepted, with the SAME body, once that channel has been deleted — every
/// leg of create / refuse / delete / release / recreate settles rather than
/// leaving a caller polling: the refusal creates nothing (the refused `Name` is
/// absent from `ListChannels` and the input still reports the first channel
/// alone), `DeleteChannel` answers 200 and carries the holder to the terminal
/// `DELETED`, the input's `AttachedChannels` empties, and the repeated create
/// answers 201 and settles the new channel in `IDLE`.
///
/// The rows span every pulled-from `InputType` the model declares
/// (`smithy_query(query="shape", shape="InputType")` and the `Sources` doc:
/// URL_PULL, RTMP_PULL, MP4_FILE, TS_FILE) beside a pushed-to and a flow input,
/// because the sequence is the same whatever the input ingests through.
#[tokio::test]
async fn a_refused_create_is_accepted_once_the_holding_channel_is_deleted() {
    // (case, the input type)
    let table: [(&str, &str); 6] = [
        ("url pull", "URL_PULL"),
        ("rtmp pull", "RTMP_PULL"),
        ("mp4 file", "MP4_FILE"),
        ("ts file", "TS_FILE"),
        ("rtmp push", "RTMP_PUSH"),
        ("mediaconnect", "MEDIACONNECT"),
    ];

    for (case, input_type) in table {
        let router = medialive();
        let held = create_input(&router, case, input_body("feed", input_type)).await;
        let input_id = held["id"].as_str().unwrap_or_default().to_string();

        // The first channel takes the input and settles out of the state its
        // create started it in.
        let body = json!({
            "name": "second",
            "encoderSettings": channel_encoder_settings(),
            "inputAttachments": [attachment("feed", &input_id)],
        });
        let (status, first) = create_channel(
            &router,
            json!({
                "name": "first",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": [attachment("feed", &input_id)],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"first\": expected 201, got {status}: {first}"
        );
        let first_id = first["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        channel_in_state(&router, case, &first_id, "IDLE").await;

        // Leg one: the second create is refused, and creates nothing.
        let (status, refusal) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the second create to be refused with 409, got {status}: \
             {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_already_attached_message(&input_id),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_already_attached_message(&input_id),
            error_message(&refusal)
        );
        let listed = listed_channels(&router, case).await;
        assert_eq!(
            listed
                .iter()
                .filter(|channel| channel["name"] == json!("second"))
                .count(),
            0,
            "case {case:?}: expected the refused name to be absent from ListChannels, got {listed:?}"
        );
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([first_id]),
            "case {case:?}: expected the input to stay attached to its one channel, got {:?}",
            read["attachedChannels"]
        );

        // Leg two: the holder's delete is answered at once and settles.
        let (status, deleting) =
            call(&router, "DELETE", &format!("/prod/channels/{first_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
        );
        channel_in_state(&router, case, &first_id, "DELETED").await;

        // Leg three: the input is released, so the identical body is accepted
        // and the channel it creates settles.
        let read = input_in_state(&router, case, &input_id, "DETACHED").await;
        assert_eq!(
            read["attachedChannels"],
            json!([]),
            "case {case:?}: expected the deleted channel to hold the input no more, got {:?}",
            read["attachedChannels"]
        );
        let (status, recreated) = create_channel(&router, body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the identical body to be accepted once the input was freed, \
             got {status}: {recreated}"
        );
        let recreated_id = recreated["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        channel_in_state(&router, case, &recreated_id, "IDLE").await;
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([recreated_id]),
            "case {case:?}: expected the input to be held by the new channel alone, got {:?}",
            read["attachedChannels"]
        );
    }
}

/// Rule (the same rule, through the other write): `UpdateChannel` refuses an
/// attachment list that would attach an input another channel holds, while a
/// list that re-declares the channel's OWN attachment is accepted — the conflict
/// is about a SECOND holder, not about the input being attached.
///
/// The rows span both sides of that distinction and the ingest families.
#[tokio::test]
async fn updating_a_channel_to_attach_a_held_input_is_refused() {
    // (case, the input type, whether the update names the OTHER channel's input)
    let table: [(&str, &str, bool); 5] = [
        ("rtmp push held by another channel", "RTMP_PUSH", true),
        ("mediaconnect held by another channel", "MEDIACONNECT", true),
        ("url pull held by another channel", "URL_PULL", true),
        ("its own attachment restated", "URL_PULL", false),
        ("its own attachment restated, pushed-to", "RTMP_PUSH", false),
    ];

    for (case, input_type, names_other) in table {
        let router = medialive();
        let held = create_input(&router, case, input_body("held", input_type)).await;
        let held_id = held["id"].as_str().unwrap_or_default().to_string();
        let own = create_input(&router, case, input_body("own", "URL_PULL")).await;
        let own_id = own["id"].as_str().unwrap_or_default().to_string();

        let (status, holder) = create_channel(
            &router,
            json!({
                "name": "holder",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": [attachment("held", &held_id)],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"holder\": expected 201, got {status}: {holder}"
        );
        let (status, edited) = create_channel(
            &router,
            json!({
                "name": "edited",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": [attachment("own", &own_id)],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"edited\": expected 201, got {status}: {edited}"
        );
        let edited_id = edited["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // An update is accepted from a channel that has stopped.
        channel_in_state(&router, case, &edited_id, "IDLE").await;

        let named = if names_other { &held_id } else { &own_id };
        let (status, response) = call(
            &router,
            "PUT",
            &format!("/prod/channels/{edited_id}"),
            Some(json!({ "inputAttachments": [attachment("named", named)] })),
        )
        .await;

        if names_other {
            assert_eq!(
                status, 409,
                "case {case:?}: expected the update to be refused with 409, got {status}: {response}"
            );
            assert_eq!(
                error_code(status, &response),
                "ConflictException",
                "case {case:?}: expected the modelled ConflictException, got {response}"
            );
            assert_eq!(
                error_message(&response),
                input_already_attached_message(&held_id),
                "case {case:?}: expected the message {:?}, got {:?}",
                input_already_attached_message(&held_id),
                error_message(&response)
            );
            let read = describe_input(&router, case, &own_id).await;
            assert_eq!(
                read["attachedChannels"],
                json!([edited_id]),
                "case {case:?}: expected the refused update to leave the attachments alone, got {:?}",
                read["attachedChannels"]
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be accepted, got {status}: {response}"
            );
            let read = describe_input(&router, case, &own_id).await;
            assert_eq!(
                read["attachedChannels"],
                json!([edited_id]),
                "case {case:?}: expected the input to stay attached to its channel, got {:?}",
                read["attachedChannels"]
            );
        }
    }
}

/// Rule: a repeated `CreateChannel` carrying the same `RequestId` (the
/// operation's `@idempotencyToken`) returns the channel the first call created
/// rather than minting another, so the input it attaches reports exactly one
/// `AttachedChannels` entry however often the create is retried.
///
/// The rows span the retry counts and the attachment shapes the rule
/// generalises over.
#[tokio::test]
async fn a_retried_create_attaches_its_input_once() {
    // (case, how many times the create is sent in all, attachments per channel)
    let table: [(&str, usize, usize); 3] = [
        ("sent twice", 2, 1),
        ("sent four times", 4, 1),
        ("sent twice, two attachments on one input", 2, 2),
    ];

    for (case, sends, attachments_per_channel) in table {
        let router = medialive();
        let input = create_input(&router, case, input_body("feed", "URL_PULL")).await;
        let input_id = input["id"].as_str().unwrap_or_default().to_string();
        let attachments: Vec<Value> = (0..attachments_per_channel)
            .map(|slot| attachment(&format!("slot-{slot}"), &input_id))
            .collect();

        let mut minted: Vec<String> = Vec::new();
        for send in 0..sends {
            let (status, created) = create_channel(
                &router,
                json!({
                    "name": "retried",
                    "requestId": "a-token-the-client-chose",
                    "encoderSettings": channel_encoder_settings(),
                    "inputAttachments": attachments.clone(),
                }),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: send {send}: expected 201, got {status}: {created}"
            );
            minted.push(
                created["channel"]["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        let first = minted.first().cloned().unwrap_or_default();
        assert!(
            minted.iter().all(|id| *id == first),
            "case {case:?}: expected every retry to answer the channel {first:?}, got {minted:?}"
        );
        assert_eq!(
            listed_channels(&router, case).await.len(),
            1,
            "case {case:?}: expected the retries to have created one channel in all"
        );
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([first]),
            "case {case:?}: expected one attached channel, got {:?}",
            read["attachedChannels"]
        );
    }
}

/// What refuses the first create of one row of
/// [`a_refused_create_records_no_idempotency_token`] — a different refusal class
/// each, repaired without touching the token the body carries.
#[derive(Clone, Copy, Debug)]
enum Refused {
    /// The input the body attaches is already held by another channel, repaired
    /// by deleting that channel: the sequence this suite is about.
    AttachedInput,
    /// The body attaches no input at all, repaired by attaching one.
    NoAttachment,
    /// The body describes a configuration this service could not run, repaired
    /// by declaring the encoder settings it left out.
    NoEncoderSettings,
}

/// Rule: a `CreateChannel` the service REFUSES writes nothing a later create can
/// see — neither a channel nor a record of the request's `@idempotencyToken`
/// `RequestId` — so once whatever refused it is gone the same body, carrying the
/// same token, is accepted, mints a channel of its own and settles in `IDLE`;
/// the token belongs to the create that really RAN, so a repeat of that body
/// answers with the channel it created rather than minting a second one.
///
/// This is the leg the refuse / delete / recreate sequence turns on: a refusal
/// that recorded the caller's token would answer the repeated create with the
/// channel the refusal never created, leaving a client polling a channel that
/// cannot settle instead of getting the 201 the accepted create earns.
///
/// The rows span the refusal classes a create can earn, because the rule is
/// about every refusal and not about one of them: the attachment conflict (409,
/// repaired by deleting the channel that holds the input), a request that
/// attaches nothing (400, repaired by attaching the input) and a configuration
/// the service could not run (422, repaired by declaring the encoder settings).
#[tokio::test]
async fn a_refused_create_records_no_idempotency_token() {
    // The one token every create of a row carries, refused and accepted alike:
    // as far as the service is concerned they are the same request.
    const TOKEN: &str = "the-token-the-client-chose";
    // The name the refused body, and then the accepted one, carries.
    const NAME: &str = "replacement";

    // (case, what refuses the first create, the status and the modelled error
    // shape that refusal earns)
    let table: [(&str, Refused, u16, &str); 3] = [
        (
            "an input another channel holds",
            Refused::AttachedInput,
            409,
            "ConflictException",
        ),
        (
            "no attachment at all",
            Refused::NoAttachment,
            400,
            "BadRequestException",
        ),
        (
            "no encoder settings",
            Refused::NoEncoderSettings,
            422,
            "UnprocessableEntityException",
        ),
    ];

    for (case, refused, expected_status, expected_code) in table {
        let router = medialive();
        let input = create_input(&router, case, input_body("feed", "URL_PULL")).await;
        let input_id = input["id"].as_str().unwrap_or_default().to_string();

        // Only the conflict row needs a channel holding the input; the others
        // are refused for the request itself.
        let holder = if matches!(refused, Refused::AttachedInput) {
            let (status, held) = create_channel(
                &router,
                json!({
                    "name": "holder",
                    "encoderSettings": channel_encoder_settings(),
                    "inputAttachments": [attachment("feed", &input_id)],
                }),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateChannel \"holder\": expected 201, got {status}: {held}"
            );
            let holder = held["channel"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            channel_in_state(&router, case, &holder, "IDLE").await;
            Some(holder)
        } else {
            None
        };

        let mut body = json!({
            "name": NAME,
            "requestId": TOKEN,
            "encoderSettings": channel_encoder_settings(),
            "inputAttachments": [attachment("feed", &input_id)],
        });
        match refused {
            Refused::AttachedInput => {}
            // An attachment list the body already carries is sent as it stands,
            // the empty one included (`crate::wire`), so this request really
            // attaches nothing.
            Refused::NoAttachment => body["inputAttachments"] = json!([]),
            Refused::NoEncoderSettings => {
                body.as_object_mut()
                    .expect("the body is a JSON object")
                    .remove("encoderSettings");
            }
        }

        let (status, refusal) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected the create to be refused with {expected_status}, got \
             {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            expected_code,
            "case {case:?}: expected the modelled {expected_code}, got {refusal}"
        );
        if let Refused::AttachedInput = refused {
            assert_eq!(
                error_message(&refusal),
                input_already_attached_message(&input_id),
                "case {case:?}: expected the message {:?}, got {:?}",
                input_already_attached_message(&input_id),
                error_message(&refusal)
            );
        }
        let listed = listed_channels(&router, case).await;
        assert_eq!(
            listed
                .iter()
                .filter(|channel| channel["name"] == json!(NAME))
                .count(),
            0,
            "case {case:?}: expected the refused name to be absent from ListChannels, got {listed:?}"
        );

        // Whatever refused the create is repaired, and the token is left
        // exactly as the refused request spelled it.
        match refused {
            Refused::AttachedInput => {
                let held = holder
                    .clone()
                    .expect("the conflict row created the channel that holds the input");
                let (status, deleting) =
                    call(&router, "DELETE", &format!("/prod/channels/{held}"), None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
                );
                input_in_state(&router, case, &input_id, "DETACHED").await;
            }
            Refused::NoAttachment => {
                body["inputAttachments"] = json!([attachment("feed", &input_id)]);
            }
            Refused::NoEncoderSettings => {
                body["encoderSettings"] = channel_encoder_settings();
            }
        }

        let (status, created) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the repaired body to be accepted, got {status}: {created}"
        );
        let created_id = created["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !created_id.is_empty() && Some(&created_id) != holder.as_ref(),
            "case {case:?}: expected the accepted create to mint a channel of its own, got \
             {created_id:?} beside the holder {holder:?}"
        );
        channel_in_state(&router, case, &created_id, "IDLE").await;

        // Only now is the token spent: the same body answers with the channel
        // the accepted create made rather than minting a second one.
        let (status, retried) = create_channel(&router, body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the retried create to be accepted, got {status}: {retried}"
        );
        assert_eq!(
            retried["channel"]["id"],
            json!(created_id),
            "case {case:?}: expected the retry to answer the channel {created_id:?}, got {:?}",
            retried["channel"]["id"]
        );
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([created_id]),
            "case {case:?}: expected the input to be held by that one channel, got {:?}",
            read["attachedChannels"]
        );
    }
}

/// Rule: an input security group is not deleted while inputs still use it, so
/// `DeleteInputSecurityGroup` is refused with 409 `ConflictException` carrying
/// "Input Security Group <id> cannot be deleted because it is still being used
/// by inputs." and the group is left exactly as it was; once those inputs'
/// deletes are accepted the group has no current user and the same delete is
/// accepted.
///
/// The rows differ along what the rule generalises over: how many inputs use the
/// group and which ingest family they belong to (a pushed-to input is REACHED
/// through the whitelist, a pulled-from one merely references it).
#[tokio::test]
async fn deleting_a_group_inputs_still_use_is_refused() {
    // (case, the types of the inputs that use the group)
    let table: [(&str, &[&str]); 4] = [
        ("one pushed-to input", &["RTMP_PUSH"]),
        ("one pulled-from input", &["URL_PULL"]),
        ("two inputs of one family", &["URL_PULL", "TS_FILE"]),
        ("two inputs of both families", &["RTMP_PUSH", "URL_PULL"]),
    ];

    for (case, types) in table {
        let router = medialive();
        let group = crate::support::input_security_group(&router).await;

        let mut input_ids: Vec<String> = Vec::new();
        for (index, input_type) in types.iter().enumerate() {
            let mut body = input_body(&format!("user-{index}"), input_type);
            body["inputSecurityGroups"] = json!([group.clone()]);
            let created = create_input(&router, case, body).await;
            input_ids.push(created["id"].as_str().unwrap_or_default().to_string());
        }
        input_ids.sort();

        let before = describe_group(&router, case, &group).await;
        assert_eq!(
            before["inputs"],
            json!(input_ids),
            "case {case:?}: expected the group to report its users, got {:?}",
            before["inputs"]
        );

        let (status, refusal) = call(
            &router,
            "DELETE",
            &format!("/prod/inputSecurityGroups/{group}"),
            None,
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the delete to be refused with 409, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_security_group_in_use_message(&group),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_security_group_in_use_message(&group),
            error_message(&refusal)
        );

        // The refusal changed nothing: the group reads back exactly as it did,
        // IN_USE rather than DELETED.
        let after = describe_group(&router, case, &group).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused delete to change nothing, got {after}"
        );
        assert_eq!(
            after["state"],
            json!("IN_USE"),
            "case {case:?}: expected the group to stay IN_USE, got {:?}",
            after["state"]
        );

        // Deleting the inputs first releases the group, and the same delete is
        // then accepted.
        for id in &input_ids {
            let (status, deleted) = call(&router, "DELETE", &format!("/prod/inputs/{id}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteInput({id}): expected 200, got {status}: {deleted}"
            );
        }
        let released = describe_group(&router, case, &group).await;
        assert_eq!(
            released["inputs"],
            json!([]),
            "case {case:?}: expected the released group to report no user, got {:?}",
            released["inputs"]
        );
        let (status, deleted) = call(
            &router,
            "DELETE",
            &format!("/prod/inputSecurityGroups/{group}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the released group's delete to be accepted, got {status}: {deleted}"
        );
        let gone = describe_group(&router, case, &group).await;
        assert_eq!(
            gone["state"],
            json!("DELETED"),
            "case {case:?}: expected the deleted group to report DELETED, got {:?}",
            gone["state"]
        );
    }
}

/// Rule: the ordinary teardown order completes — deleting the channel detaches
/// the input it held, the input's own delete is then accepted with 200,
/// answering the input it deleted in `DELETING` with an empty
/// `AttachedChannels`, the clock settles it into the terminal `DELETED` with its
/// ingest endpoints released (`Destinations` empty), and the security group that
/// admitted it is deletable once no input uses it.
///
/// The rows span the ingest families, so what is torn down is the relationship
/// and not one input type: a pushed-to input reports the endpoints the delete
/// releases, a pulled-from one reports none to begin with.
#[tokio::test]
async fn the_ordinary_teardown_order_completes() {
    // (case, the input's type, how many ingest endpoints it reports while live)
    let table: [(&str, &str, usize); 3] = [
        ("pushed-to input with two endpoints", "RTMP_PUSH", 2),
        ("pulled-from input", "URL_PULL", 0),
        ("file input", "TS_FILE", 0),
    ];

    for (case, input_type, endpoints) in table {
        let router = medialive();
        let group = crate::support::input_security_group(&router).await;
        let mut body = input_body("feed", input_type);
        body["inputSecurityGroups"] = json!([group.clone()]);
        let input = create_input(&router, case, body).await;
        let input_id = input["id"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            input["destinations"].as_array().map(Vec::len),
            Some(endpoints),
            "case {case:?}: expected {endpoints} ingest endpoint(s), got {:?}",
            input["destinations"]
        );

        let (status, channel) = create_channel(
            &router,
            json!({
                "name": "live",
                "encoderSettings": channel_encoder_settings(),
                "inputAttachments": [attachment("feed", &input_id)],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel: expected 201, got {status}: {channel}"
        );
        let channel_id = channel["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        channel_in_state(&router, case, &channel_id, "IDLE").await;

        // While the channel holds it, the input is ATTACHED and its own delete
        // is refused.
        let (status, refusal) =
            call(&router, "DELETE", &format!("/prod/inputs/{input_id}"), None).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the attached input's delete to be refused, got {status}: {refusal}"
        );

        let (status, deleting) =
            call(&router, "DELETE", &format!("/prod/channels/{channel_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
        );

        let detached = describe_input(&router, case, &input_id).await;
        assert_eq!(
            detached["state"],
            json!("DETACHED"),
            "case {case:?}: expected the input to be DETACHED once its channel is deleted, got {:?}",
            detached["state"]
        );
        assert_eq!(
            detached["attachedChannels"],
            json!([]),
            "case {case:?}: expected no attached channel, got {:?}",
            detached["attachedChannels"]
        );

        let (status, deleted) =
            call(&router, "DELETE", &format!("/prod/inputs/{input_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the detached input's delete to succeed, got {status}: {deleted}"
        );
        assert_eq!(
            deleted["state"],
            json!("DELETING"),
            "case {case:?}: expected the delete to answer DELETING, got {:?}",
            deleted["state"]
        );
        assert_eq!(
            deleted["attachedChannels"],
            json!([]),
            "case {case:?}: expected the delete to answer an empty attachedChannels, got {:?}",
            deleted["attachedChannels"]
        );
        assert_eq!(
            deleted["id"],
            json!(input_id),
            "case {case:?}: expected the delete to answer the input it deleted, got {deleted}"
        );
        // Every member of the input's projection is answered, not an empty body.
        for member in ["arn", "id", "type", "state", "attachedChannels", "securityGroups"] {
            assert!(
                !deleted[member].is_null(),
                "case {case:?}: expected the delete to report {member}, got {deleted}"
            );
        }

        // The clock owes the terminal state, which a client polls for.
        let settled = input_in_state(&router, case, &input_id, "DELETED").await;
        assert_eq!(
            settled["destinations"],
            json!([]),
            "case {case:?}: expected the deleted input to report no ingest endpoint, got {:?}",
            settled["destinations"]
        );
        assert_eq!(
            settled["attachedChannels"],
            json!([]),
            "case {case:?}: expected the deleted input to report no attached channel, got {:?}",
            settled["attachedChannels"]
        );

        // And the group it was admitted through is now deletable.
        let released = describe_group(&router, case, &group).await;
        assert_eq!(
            released["state"],
            json!("IDLE"),
            "case {case:?}: expected the released group to be IDLE, got {:?}",
            released["state"]
        );
        let (status, group_deleted) = call(
            &router,
            "DELETE",
            &format!("/prod/inputSecurityGroups/{group}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group's delete to be accepted, got {status}: {group_deleted}"
        );
    }
}

/// One row of the convergence table: the input's ingest family, the SHAPE of the
/// channel write the sequence is driven with, and whether the clock is allowed
/// to carry the holder's accepted delete on into the terminal `DELETED` before
/// the rest of the sequence is driven.
struct Convergence {
    case: &'static str,
    input_type: &'static str,
    /// The `ChannelClass` the creates name, or `None` to leave the member out
    /// and let the service apply its own default. A row that names one carries
    /// `destinations` destinations beside it, each with one per-encoder
    /// `Settings` entry per pipeline of that class ([`per_pipeline_settings`]),
    /// so the create describes a channel whose outputs the class can feed.
    channel_class: Option<&'static str>,
    /// How many `Destinations` entries the creates of a row that names a class
    /// declare — none, one, or several, because what a channel delivers to is no
    /// part of which channel holds its input.
    destinations: usize,
    /// Whether the creates name the role the channel RUNS AS (`Channel$RoleArn`,
    /// "An optional Amazon Resource Name (ARN) of the role to assume when
    /// running the Channel"), which is resolved against this account's IAM
    /// before anything is stored.
    names_a_role: bool,
    /// Whether the refused create and the create that repeats it carry the SAME
    /// `@idempotencyToken` `RequestId`, the way a client that retries one
    /// prepared request body does. With `None` the harness fills a fresh token
    /// per call, the way an SDK fills one per request.
    pinned_request_id: Option<&'static str>,
    /// Whether the holder is polled into the terminal `DELETED` before the input
    /// is read back and the refused create is repeated. With `false` the rest of
    /// the sequence is driven inside the transient `DELETING` window, which is
    /// what asks whether the release is owed by the ACCEPTANCE of the delete
    /// rather than by the clock.
    settle_the_holder: bool,
}

/// How many encoding pipelines a channel class gives a channel: one for
/// `SINGLE_PIPELINE` and two for `STANDARD`, the two values the model declares
/// (`smithy_query(query="shape", shape="ChannelClass")`: "A standard channel has
/// two encoding pipelines and a single pipeline channel only has one").
///
/// It decides both how many per-encoder `Settings` entries a destination carries
/// ([`per_pipeline_settings`]) and how many `EgressEndpoints` — "The endpoints
/// where outgoing connections initiate from" — the channel reports.
fn pipelines_of(class: &str) -> usize {
    match class {
        "SINGLE_PIPELINE" => 1,
        "STANDARD" => 2,
        other => panic!("no such ChannelClass: {other:?}"),
    }
}

/// One per-encoder `Settings` entry per pipeline of `class`
/// ([`pipelines_of`]), which is what a channel write requires of every
/// destination that declares the member —
/// `crate::channel_class_destination_settings` is the suite about THAT rule.
fn per_pipeline_settings(class: &str) -> Value {
    Value::Array(
        (0..pipelines_of(class))
            .map(|pipeline| json!({ "url": format!("s3://bucket/pipeline-{pipeline}") }))
            .collect(),
    )
}

/// The role a row that names one runs its channels as, spelled as an IAM role
/// ARN of this account.
fn channel_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/MediaLiveAccessRole")
}

/// The `CreateChannel` body one convergence row sends under `name`: the
/// attachment the sequence is about and the encoder settings every channel
/// configuration declares, plus whatever that row's request SHAPE adds — the
/// class with a destination its pipelines can feed and the role the channel runs
/// as.
///
/// `request_id` is the `@idempotencyToken` the body pins; `None` leaves the
/// member to the harness, which fills a fresh one per call the way an SDK does.
/// Only the refused create and the create that repeats it pin one — the holder's
/// create carries a token of its own, because a create that reused the holder's
/// token would be a RETRY of it rather than a second channel on its input.
fn channel_body(
    row: &Convergence,
    name: &str,
    input_id: &str,
    request_id: Option<&str>,
) -> Value {
    let mut body = json!({
        "name": name,
        "encoderSettings": channel_encoder_settings(),
        "inputAttachments": [attachment("feed", input_id)],
    });
    if let Some(class) = row.channel_class {
        body["channelClass"] = json!(class);
        body["destinations"] = Value::Array(
            (0..row.destinations)
                .map(|slot| {
                    json!({
                        "id": format!("out-{slot}"),
                        "settings": per_pipeline_settings(class),
                    })
                })
                .collect(),
        );
    }
    if row.names_a_role {
        body["roleArn"] = json!(channel_role_arn());
    }
    if let Some(request_id) = request_id {
        body["requestId"] = json!(request_id);
    }
    body
}

/// Rule: every leg of the exclusivity teardown sequence is answered out of the
/// state the call before it left behind, so no leg of it waits on the clock — a
/// channel whose delete has been ACCEPTED attaches nothing any more, in the
/// transient `DELETING` step as much as in the terminal `DELETED` state it
/// settles into. From the instant `DeleteChannel` returns, therefore, the input
/// reports an empty `AttachedChannels` and `DETACHED`, the `CreateChannel` that
/// was refused 409 for that input is accepted 201, and the input's own delete is
/// accepted rather than refused as busy.
///
/// This is the whole sequence a client runs to roll out a configuration change —
/// refuse, delete, recreate on the same input, tear down — and it is asserted
/// here WITHOUT a poll between the delete and the reads that follow it, because
/// a leg that needed one would be a leg a caller has to wait on.
///
/// The rows differ along what the rule generalises over: the phase of the
/// holder's accepted delete the rest of the sequence is driven in (the transient
/// step and the terminal state), the ingest family the input belongs to
/// (`smithy_query(query="shape", shape="InputType")`: source URLs this service
/// pulls from, an endpoint an upstream system pushes to, a MediaConnect flow) —
/// the sequence is about the attachment, not about how the stream arrives — and
/// the SHAPE of the channel write it is driven with: the class the creates name
/// (with however many destinations the row declares, each carrying one
/// per-encoder settings entry per pipeline of that class), whether they name the
/// role the channel runs as, which is resolved against IAM before anything is
/// stored, and whether the refused create and the create that repeats it carry
/// the same `@idempotencyToken` `RequestId` — the way a client that retries one
/// prepared body does, which the refusal must not have spent, or the repeat
/// would resolve to a channel it never created.
///
/// A row that names a class reads the recreated channel back for that class, for
/// the destinations it declared and for one `EgressEndpoints` entry per pipeline
/// of the class, so it proves a real channel of its own shape was created rather
/// than anything carried over from the refused request.
#[tokio::test]
async fn every_leg_of_the_exclusivity_sequence_is_answered_from_settled_state() {
    let table: [Convergence; 8] = [
        Convergence {
            case: "url pull, inside the DELETING window",
            input_type: "URL_PULL",
            channel_class: None,
            destinations: 0,
            names_a_role: false,
            pinned_request_id: None,
            settle_the_holder: false,
        },
        Convergence {
            case: "url pull, once the delete settled",
            input_type: "URL_PULL",
            channel_class: None,
            destinations: 0,
            names_a_role: false,
            pinned_request_id: None,
            settle_the_holder: true,
        },
        Convergence {
            case: "rtmp push, inside the DELETING window",
            input_type: "RTMP_PUSH",
            channel_class: None,
            destinations: 0,
            names_a_role: false,
            pinned_request_id: None,
            settle_the_holder: false,
        },
        Convergence {
            case: "mediaconnect, once the delete settled",
            input_type: "MEDIACONNECT",
            channel_class: None,
            destinations: 0,
            names_a_role: false,
            pinned_request_id: None,
            settle_the_holder: true,
        },
        Convergence {
            case: "url pull, single pipeline with a destination and a role, one pinned token",
            input_type: "URL_PULL",
            channel_class: Some("SINGLE_PIPELINE"),
            destinations: 1,
            names_a_role: true,
            pinned_request_id: Some("rollout-token"),
            settle_the_holder: true,
        },
        Convergence {
            case: "rtmp push, standard class with a role, one pinned token, inside the DELETING \
                   window",
            input_type: "RTMP_PUSH",
            channel_class: Some("STANDARD"),
            destinations: 1,
            names_a_role: true,
            pinned_request_id: Some("rollout-token"),
            settle_the_holder: false,
        },
        Convergence {
            case: "url pull, single pipeline delivering to no destination at all",
            input_type: "URL_PULL",
            channel_class: Some("SINGLE_PIPELINE"),
            destinations: 0,
            names_a_role: false,
            pinned_request_id: None,
            settle_the_holder: true,
        },
        Convergence {
            case: "url pull, standard class delivering to two destinations, inside the DELETING \
                   window",
            input_type: "URL_PULL",
            channel_class: Some("STANDARD"),
            destinations: 2,
            names_a_role: true,
            pinned_request_id: Some("rollout-token"),
            settle_the_holder: false,
        },
    ];

    for row in table {
        let case = row.case;
        let router = medialive();
        let held = create_input(&router, case, input_body("feed", row.input_type)).await;
        let input_id = held["id"].as_str().unwrap_or_default().to_string();

        // Leg one: the holder takes the input and settles out of the state its
        // create started it in.
        let (status, holder) =
            create_channel(&router, channel_body(&row, "holder", &input_id, None)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"holder\": expected 201, got {status}: {holder}"
        );
        let holder_id = holder["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        channel_in_state(&router, case, &holder_id, "IDLE").await;

        // Leg two: the second create is refused, and creates nothing.
        let body = channel_body(&row, "replacement", &input_id, row.pinned_request_id);
        // The shape the repeated create asks for, read back from the channel it
        // creates in leg five once that body has been sent.
        let requested_destinations = body["destinations"].clone();
        let requested_role = body.get("roleArn").cloned().unwrap_or(Value::Null);
        let (status, refusal) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the double booking to be refused with 409, got {status}: \
             {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_already_attached_message(&input_id),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_already_attached_message(&input_id),
            error_message(&refusal)
        );
        let listed = listed_channels(&router, case).await;
        assert_eq!(
            listed
                .iter()
                .filter(|channel| channel["name"] == json!("replacement"))
                .count(),
            0,
            "case {case:?}: expected the refused name to be absent from ListChannels, got {listed:?}"
        );
        // And the input is still held by its holder alone: a refused create took
        // nothing over.
        let held_through_the_refusal = describe_input(&router, case, &input_id).await;
        assert_eq!(
            held_through_the_refusal["attachedChannels"],
            json!([holder_id]),
            "case {case:?}: expected the refused create to leave the input with its holder, got \
             {:?}",
            held_through_the_refusal["attachedChannels"]
        );

        // Leg three: the holder's delete is ACCEPTED, which is what releases the
        // input.
        let (status, deleting) =
            call(&router, "DELETE", &format!("/prod/channels/{holder_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
        );
        assert_eq!(
            deleting["state"],
            json!("DELETING"),
            "case {case:?}: expected the accepted delete to answer DELETING, got {:?}",
            deleting["state"]
        );
        if row.settle_the_holder {
            channel_in_state(&router, case, &holder_id, "DELETED").await;
        }

        // Leg four: the input is free on the very next read — no poll, because
        // the acceptance above is what owed the release.
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([]),
            "case {case:?}: expected the accepted delete to release the input at once, got {:?}",
            read["attachedChannels"]
        );
        assert_eq!(
            read["state"],
            json!("DETACHED"),
            "case {case:?}: expected the released input to be DETACHED, got {:?}",
            read["state"]
        );

        // Leg five: the body refused in leg two is accepted unchanged, and the
        // channel it creates settles.
        let (status, recreated) = create_channel(&router, body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the refused body to be accepted once the input was freed, \
             got {status}: {recreated}"
        );
        let recreated_id = recreated["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // A channel of its own, not the holder answered again: the refusal spent
        // no `RequestId`, so a repeat under the SAME token creates rather than
        // replaying.
        assert_ne!(
            recreated_id, holder_id,
            "case {case:?}: expected the repeat to create a channel of its own, got the holder \
             {holder_id} back: {recreated}"
        );
        // And it is the channel the request described: the class it asked for,
        // the destinations it declared, the role it runs as, and one egress
        // endpoint per pipeline of that class — read out of the settled record.
        let settled = channel_in_state(&router, case, &recreated_id, "IDLE").await;
        if let Some(class) = row.channel_class {
            assert_eq!(
                settled["channelClass"],
                json!(class),
                "case {case:?}: expected the recreated channel to carry the class it asked for, \
                 got {:?}",
                settled["channelClass"]
            );
            let expected = stored_channel_member("destinations", &requested_destinations);
            assert_eq!(
                settled["destinations"], expected,
                "case {case:?}: expected the destinations {expected}, got {:?}",
                settled["destinations"]
            );
            assert_eq!(
                settled["roleArn"], requested_role,
                "case {case:?}: expected the recreated channel to run under the role the body \
                 named ({requested_role}), got {:?}",
                settled["roleArn"]
            );
            assert_eq!(
                settled["egressEndpoints"].as_array().map(Vec::len),
                Some(pipelines_of(class)),
                "case {case:?}: expected one egress endpoint per pipeline of the class, got {:?}",
                settled["egressEndpoints"]
            );
        }
        let read = describe_input(&router, case, &input_id).await;
        assert_eq!(
            read["attachedChannels"],
            json!([recreated_id]),
            "case {case:?}: expected the input to be held by the new channel alone, got {:?}",
            read["attachedChannels"]
        );

        // Leg six: the teardown a client runs afterwards is answered too — the
        // replacement's delete releases the input, so the input's own delete is
        // accepted rather than refused as busy.
        let (status, torn_down) = call(
            &router,
            "DELETE",
            &format!("/prod/channels/{recreated_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel (replacement): expected 200, got {status}: {torn_down}"
        );
        let (status, deleted_input) =
            call(&router, "DELETE", &format!("/prod/inputs/{input_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the released input's delete to be accepted, got {status}: \
             {deleted_input}"
        );
        assert_eq!(
            deleted_input["state"],
            json!("DELETING"),
            "case {case:?}: expected the input's accepted delete to answer DELETING, got {:?}",
            deleted_input["state"]
        );
    }
}
