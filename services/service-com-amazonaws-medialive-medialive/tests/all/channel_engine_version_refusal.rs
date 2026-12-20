// SPDX-License-Identifier: CC0-1.0

//! The engine version GATE on a channel's pin, end to end over the restJson1
//! wire.
//!
//! The rule under test: a channel can only run on an engine version the account
//! is OFFERED — the set `ListVersions` "retrieves … of all the encoder engine
//! versions that are available in this AWS account" — so every writer of a
//! channel's pin (`CreateChannel`, `UpdateChannel`) resolves
//! `ChannelEngineVersion.Version` against that catalogue and refuses a build
//! identifier it does not offer with 409 `ConflictException` and the fixed
//! sentence of that refusal class around the identifier the request named,
//! carrying no `ValidationErrors`; nothing is created and nothing is changed for
//! the refused request. The documented reset value (`DEFAULT`) is not a build
//! identifier and is never resolved, and a request that names no engine version
//! asks for nothing to resolve.
//!
//! The rows differ along what the rule generalises over: whether the catalogue
//! holds the identifier at all, whether it holds it past its `ExpirationDate`, the
//! FORM of the identifier (a dotted release label, a pre-release suffix, a label
//! of another shape), the reset value, no member at all, and which writer the pin
//! goes through. The last two suites span the ORDER the gate runs in and an
//! account the service has published nothing to.
//!
//! Nothing here invents an engine version: an engine version is published by the
//! SERVICE and no operation of this one creates one, so the catalogue the rows
//! resolve against is installed through the store's own type, exactly as
//! [`crate::engine_version_catalog`] does.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    unoffered_engine_version_message, ChannelEngineVersionCatalog, ChannelEngineVersionRecord,
    DEFAULT_ENGINE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::wait_for_the_clock;
use crate::engine_version_catalog::{install, shifted};
use crate::support::{pushed_to_attachable_input, resolved_channel_body};
use crate::wire::{call, error_code, error_message, medialive, medialive_with_engine, Medialive};

/// The channel collection URI
/// (`smithy_query(query="operation", operation="CreateChannel")`:
/// `POST /prod/channels`).
const CHANNELS: &str = "/prod/channels";

/// The catalogue every row installs, as `(build identifier, seconds from the base
/// instant it was released, seconds from it that it expires)`: one entry still
/// available and one already past its expiry, so a row can name either.
const CATALOGUE: &[(&str, i64, i64)] = &[("2.0.0", -300, 3_600), ("2.1.0", -200, -60)];

/// The entry of [`CATALOGUE`] the account is still offered.
const OFFERED: &str = "2.0.0";

/// The entry of [`CATALOGUE`] that is past its `ExpirationDate`, so the account is
/// no longer offered it.
const EXPIRED: &str = "2.1.0";

/// A router whose account has [`CATALOGUE`] published to it.
fn router_with_catalogue() -> Medialive {
    let (router, engine) = medialive_with_engine();
    let base = SystemTime::now();
    install(
        &engine,
        ChannelEngineVersionCatalog::of(CATALOGUE.iter().map(|(version, released, expires)| {
            ChannelEngineVersionRecord::expiring(
                (*version).to_string(),
                shifted(base, *released),
                shifted(base, *expires),
            )
        })),
    );
    router
}

/// `CreateChannel` with `body`, resolved into a configuration this service can
/// run.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let body = resolved_channel_body(router, body).await;
    call(router, "POST", CHANNELS, Some(body)).await
}

/// `UpdateChannel` on `id`.
async fn update_channel(router: &MultiServiceRouter, id: &str, body: Value) -> (u16, Value) {
    call(router, "PUT", &format!("{CHANNELS}/{id}"), Some(body)).await
}

/// The ids `ListChannels` reports, so a refused create can be shown to have
/// created nothing.
async fn listed_channel_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "GET", CHANNELS, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListChannels to answer 200, got {status}: {body}"
    );
    body["channels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|channel| channel["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// `DescribeChannel`, answering the channel it reports.
async fn described(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("{CHANNELS}/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeChannel to answer 200, got {status}: {body}"
    );
    body
}

/// Assert one answer is the refusal the gate makes for `version`: the modelled
/// 409, the fixed sentence around the identifier the request named, and no
/// validation errors.
fn assert_refused(case: &str, writer: &str, version: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 409,
        "case {case:?}/{writer}: expected 409 for the unoffered version {version:?}, \
         got {status}: {body}"
    );
    assert_eq!(
        error_code(status, body),
        "ConflictException",
        "case {case:?}/{writer}: expected ConflictException, got {body}"
    );
    assert_eq!(
        error_message(body),
        unoffered_engine_version_message(version),
        "case {case:?}/{writer}: expected the refusal to name the rejected version, got {:?}",
        error_message(body)
    );
    assert_eq!(
        body.get("validationErrors").cloned().unwrap_or(Value::Null),
        Value::Null,
        "case {case:?}/{writer}: expected no validationErrors on this refusal, got {body}"
    );
}

/// One row: the identifier a request names and whether the account is offered it.
struct Row {
    case: &'static str,
    /// The `channelEngineVersion.version` the request names, or `None` for a
    /// request that names no engine version member at all.
    version: Option<&'static str>,
    /// Whether the writer must accept it.
    accepted: bool,
}

/// Rule: both writers of a channel's pin accept exactly the build identifiers the
/// account is offered, and refuse every other one with the fixed sentence of that
/// class while writing nothing.
#[tokio::test]
async fn a_pin_the_account_is_not_offered_is_refused_by_both_writers() {
    let table = [
        Row {
            case: "the identifier the catalogue offers",
            version: Some(OFFERED),
            accepted: true,
        },
        Row {
            case: "an identifier past its expiration date",
            version: Some(EXPIRED),
            accepted: false,
        },
        Row {
            case: "an identifier the catalogue never held",
            version: Some("0.0.0-unlisted"),
            accepted: false,
        },
        Row {
            case: "an identifier of another form entirely",
            version: Some("engine-2026.10-beta"),
            accepted: false,
        },
        Row {
            case: "a release of the offered series the catalogue does not hold",
            version: Some("2.0.1"),
            accepted: false,
        },
        Row {
            case: "the documented reset value",
            version: Some(DEFAULT_ENGINE_VERSION),
            accepted: true,
        },
        Row {
            case: "no engine version member at all",
            version: None,
            accepted: true,
        },
    ];

    for Row {
        case,
        version,
        accepted,
    } in table
    {
        let router = router_with_catalogue();

        // The CREATE writer.
        let mut request = json!({ "name": "engine-version-gate" });
        if let Some(version) = version {
            request["channelEngineVersion"] = json!({ "version": version });
        }
        let (status, answered) = create_channel(&router, request).await;

        if !accepted {
            let version = version.unwrap_or_default();
            assert_refused(case, "CreateChannel", version, status, &answered);
            // No channel was created for the refused request.
            assert!(
                listed_channel_ids(&router, case).await.is_empty(),
                "case {case:?}: expected the refused create to have created no channel"
            );

            // The UPDATE writer refuses the same identifier on a channel that
            // already exists, and leaves the pin it had.
            let (status, created) = create_channel(
                &router,
                json!({
                    "name": "already-pinned",
                    "channelEngineVersion": { "version": OFFERED },
                }),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected the control create to answer 201, got {status}: {created}"
            );
            let id = created["channel"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            wait_for_the_clock();

            let (status, refused) = update_channel(
                &router,
                &id,
                json!({ "channelEngineVersion": { "version": version } }),
            )
            .await;
            assert_refused(case, "UpdateChannel", version, status, &refused);
            let read = described(&router, case, &id).await;
            assert_eq!(
                read["channelEngineVersion"]["version"],
                json!(OFFERED),
                "case {case:?}: expected the refused update to leave the pin alone, got {:?}",
                read["channelEngineVersion"]
            );
            continue;
        }

        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateChannel to answer 201, got {status}: {answered}"
        );
        // An accepted value is stored as the pin it asked for: the reset value
        // and an absent member leave the channel un-pinned.
        let pinned = version.filter(|version| *version != DEFAULT_ENGINE_VERSION);
        let id = answered["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let read = described(&router, case, &id).await;
        assert_eq!(
            read["channelEngineVersion"]["version"],
            pinned.map_or(Value::Null, |version| json!(version)),
            "case {case:?}: expected the channel to report the pin {pinned:?}, got {:?}",
            read["channelEngineVersion"]
        );

        // And the same value is accepted by the other writer too.
        wait_for_the_clock();
        let (status, updated) = update_channel(
            &router,
            &id,
            json!({ "channelEngineVersion": { "version": version.unwrap_or(DEFAULT_ENGINE_VERSION) } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateChannel to accept the same value, got {status}: \
             {updated}"
        );
    }
}

/// Rule, the ORDER half: the engine version is resolved BEFORE the inputs the
/// request attaches, so a create that both pins a version the account is not
/// offered and attaches an input another channel already holds is told about the
/// version — and the same create with an offered version is then told about the
/// attachment, which is how both rules are shown to be live.
#[tokio::test]
async fn the_version_gate_runs_ahead_of_the_input_attachment_rules() {
    let case = "an unoffered version and a double-booked input";
    let router = router_with_catalogue();
    let input = pushed_to_attachable_input(&router, "shared-ingest").await;
    let attachments = json!([{ "inputAttachmentName": "ingest", "inputId": input }]);

    let (status, held) = create_channel(
        &router,
        json!({ "name": "holder", "inputAttachments": attachments.clone() }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the holding create to answer 201, got {status}: {held}"
    );
    let holder = held["channel"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let unlisted = "0.0.0-unlisted";
    let (status, refused) = create_channel(
        &router,
        json!({
            "name": "second",
            "inputAttachments": attachments.clone(),
            "channelEngineVersion": { "version": unlisted },
        }),
    )
    .await;
    assert_refused(case, "CreateChannel", unlisted, status, &refused);

    // With an offered version the very same request is refused for the
    // attachment instead, so the version gate did not swallow that rule.
    let (status, refused) = create_channel(
        &router,
        json!({
            "name": "second",
            "inputAttachments": attachments,
            "channelEngineVersion": { "version": OFFERED },
        }),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected the double-booked attachment to be refused, got {status}: \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!("inputId={input} is already attached"),
        "case {case:?}: expected the attachment refusal, got {:?}",
        error_message(&refused)
    );

    // Only the holding channel was ever created.
    assert_eq!(
        listed_channel_ids(&router, case).await,
        vec![holder],
        "case {case:?}: expected neither refused create to have created a channel"
    );
}

/// Rule, on the account the service has published nothing to: an account offered
/// no engine version offers none to pin, so every build identifier is refused —
/// while the reset value and an absent member still create a channel.
#[tokio::test]
async fn an_account_offered_no_version_refuses_every_pin() {
    let case = "an account with an empty catalogue";
    let router = medialive();

    for version in ["1.0.0", OFFERED, "engine-2026.10-beta"] {
        let (status, refused) = create_channel(
            &router,
            json!({
                "name": "pinned-on-an-empty-catalogue",
                "channelEngineVersion": { "version": version },
            }),
        )
        .await;
        assert_refused(case, "CreateChannel", version, status, &refused);
    }

    for (step, body) in [
        (
            "the reset value",
            json!({
                "name": "reset",
                "channelEngineVersion": { "version": DEFAULT_ENGINE_VERSION },
            }),
        ),
        ("no engine version member", json!({ "name": "unpinned" })),
    ] {
        let (status, created) = create_channel(&router, body).await;
        assert_eq!(
            status, 201,
            "case {case:?}/{step}: expected CreateChannel to answer 201, got {status}: {created}"
        );
        assert_eq!(
            created["channel"]["channelEngineVersion"],
            Value::Null,
            "case {case:?}/{step}: expected an un-pinned channel, got {:?}",
            created["channel"]["channelEngineVersion"]
        );
    }
}
