// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a `GetMedia` continuation token may be presented in.
//!
//! The rule under test, one level above any single call:
//!
//! > A continuation token is a resumption credential Kinesis Video Streams issues, not a
//! > value a caller composes, so it is current only for a window that runs from the instant
//! > it was minted. A read presenting a token of the stream it addresses INSIDE that window
//! > resumes where that token was minted; a read presenting one after the window has closed
//! > is refused with the class the model declares for a credential that is no longer current
//! > — `NotAuthorizedException`, HTTP 401, "The caller is not authorized to perform an
//! > operation on the given stream, or the token has expired" — and serves nothing. A token
//! > whose window has closed is never handed out again either: a later read of the same
//! > position mints a fresh one.
//!
//! The rows span what the rule generalises over: HOW LONG AGO the token was minted (as it
//! was handed out, half a window, most of a window, exactly one window, two windows), WHICH
//! cursor of the log the token names (the first chunk's, one between the ends, and the one at
//! the end of the log, which would otherwise resume with an empty payload), and both
//! identifier forms the request addresses the stream with. Where the window's edge falls to
//! the millisecond is pinned against stated instants by the unit table beside the token
//! itself, so no row here races the emulator's own clock.
//!
//! Nothing here sleeps and no case bounds a wait: a token states the instant it was minted,
//! so a token minted a stated span ago is reached by asking the store for the text that
//! token reads as — the state a client that paused between two reads would have found.

use std::time::Duration;

use bytes::Bytes;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, json, status, Harness};
use crate::get_media::split_payload;
use crate::refusal_message_fidelity::message;

/// The chunks every stream in this suite is seeded with: three of different lengths and
/// contents, so a token handed out with one chunk resumes with media the payload can be
/// checked against, and the one handed out with the last chunk resumes with none.
const MEDIA: &[&[u8]] = &[b"expiry-first-chunk", b"2", b"\x00\xff-expiry-third-chunk"];

/// The tag the chunk framing hands the continuation token out in
/// (`GetMediaOutput$Payload`: "AWS_KINESISVIDEO_CONTINUATION_TOKEN (UTF-8 string) - In the
/// event your `GetMedia` call terminates, you can use this continuation token in your next
/// request to get the next chunk where the last request terminated").
const CONTINUATION_TOKEN_TAG: &str = "AWS_KINESISVIDEO_CONTINUATION_TOKEN";

/// The status, code and sentence a read presenting a token past its window is refused with,
/// written out here rather than read off the handler's own constants: a test that re-asserted
/// those would follow any drift of them instead of pinning the contract.
///
/// Source: `GetMedia` declares `NotAuthorizedException` with `httpError` 401, documented
/// "Status Code: 403, The caller is not authorized to perform an operation on the given
/// stream, or the token has expired."
/// (`smithy_query(query="shape", shape="NotAuthorizedException",
/// model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`)
/// — the status is the response's own, and the sentence is the rest of that text.
const NOT_AUTHORIZED_STATUS: u16 = 401;
const NOT_AUTHORIZED_CODE: &str = "NotAuthorizedException";
const EXPIRED_TOKEN_MESSAGE: &str = "The caller is not authorized to perform an operation on \
                                     the given stream, or the token has expired.";

/// A `CONTINUATION_TOKEN` start selector over `token`.
fn selector(token: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "CONTINUATION_TOKEN",
        "ContinuationToken": token,
    })
}

/// Create `name`, produce [`MEDIA`] to it and read the whole log once, answering the stream's
/// ARN and the token handed out with each chunk — one cursor per chunk, in the order the
/// chunks were delivered.
async fn seeded_stream(harness: &Harness, name: &str) -> (String, Vec<String>) {
    let arn = harness.create_stream(name).await;
    harness.produce(Some(name), None, MEDIA);
    let read = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&read),
        200,
        "setup {name:?}: the whole log must read back, got {} ({})",
        status(&read),
        error_code(&read)
    );
    let tokens: Vec<String> = split_payload(name, read.body(), MEDIA)
        .iter()
        .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
        .collect();
    assert_eq!(
        tokens.len(),
        MEDIA.len(),
        "setup {name:?}: expected one cursor per chunk, got {tokens:?}"
    );
    assert!(
        tokens.iter().all(|token| !token.is_empty()),
        "setup {name:?}: every chunk must carry a continuation token, got {tokens:?}"
    );
    (arn, tokens)
}

/// The token a client holds, as it reads had it been minted `by` earlier.
///
/// A token's window runs from the instant it was minted, so this is the state a client that
/// paused for `by` between two reads would have found, reached without pausing.
fn minted_earlier(harness: &Harness, arn: &str, token: &str, by: Duration) -> String {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let mut store = state.lock();
    store
        .aged_continuation_cursor(token, arn, by)
        .unwrap_or_else(|| {
            panic!("setup \"age {token:?} by {by:?}\": the stream's log must hold that cursor")
        })
}

/// Assert that `response` is the modelled refusal of a credential that is no longer current,
/// and that it states nothing of the request.
fn assert_refused_as_expired(
    case: &str,
    response: &http::Response<Bytes>,
    token: &str,
    identifier: &str,
) {
    assert_eq!(
        status(response),
        NOT_AUTHORIZED_STATUS,
        "case {case:?}: expected HTTP {NOT_AUTHORIZED_STATUS}, got {} ({}) {:?}",
        status(response),
        error_code(response),
        json(response)
    );
    assert_eq!(
        error_code(response),
        NOT_AUTHORIZED_CODE,
        "case {case:?}: expected {NOT_AUTHORIZED_CODE}, got {:?}",
        error_code(response)
    );
    assert_eq!(
        message(response),
        EXPIRED_TOKEN_MESSAGE,
        "case {case:?}: expected the class's sentence, got {:?}",
        message(response)
    );
    let stated = message(response);
    assert!(
        !stated.contains(token) && !stated.contains(identifier),
        "case {case:?}: the refusal must state neither the token nor the stream, got {stated:?}"
    );
}

/// RULE: a continuation token resumes the read it was minted for while its window is open,
/// and is refused with the modelled not-authorized/expired class once that window has
/// closed.
#[tokio::test]
async fn a_continuation_token_is_presentable_until_its_window_has_closed() {
    let window = media::state::CONTINUATION_TOKEN_LIFETIME;

    // Rows differ along how long ago the presented token was minted, across the window's
    // boundary: its own instant, inside it, well inside its last stretch, exactly one window,
    // and well past one. Each live row keeps generous room before the boundary, since the
    // emulator's own clock runs on while the row is served; where the boundary falls to the
    // millisecond is pinned against a stated instant instead, by the unit table of
    // `crate::…state::continuation_token`.
    let rows: &[(&str, Duration, bool)] = &[
        ("as it was handed out", Duration::ZERO, true),
        ("half a window ago", window / 2, true),
        ("most of a window ago", window - window / 5, true),
        ("exactly one window ago", window, false),
        ("two windows ago", window * 2, false),
    ];

    for (index, (case, minted_ago, live)) in rows.iter().enumerate() {
        // One stream per row, so a row reads a cursor no other row has touched.
        let harness = Harness::new();
        let name = format!("token-window-{index}");
        let (arn, tokens) = seeded_stream(&harness, &name).await;
        // The cursor handed out with the FIRST chunk, which resumes with the chunks the log
        // holds after it.
        let presented = minted_earlier(&harness, &arn, &tokens[0], *minted_ago);
        let response = harness
            .get_media(
                &serde_json::json!({ "StreamName": name }),
                selector(&presented),
            )
            .await;
        if *live {
            assert_eq!(
                status(&response),
                200,
                "case {case:?}: a token inside its window must resume the read, got {} ({}) {:?}",
                status(&response),
                error_code(&response),
                json(&response)
            );
            // The chunks after the one the token was handed out with, and nothing else:
            // `split_payload` is what checks the payload is exactly those, framed.
            let resumed = split_payload(case, response.body(), &MEDIA[1..]);
            assert_eq!(
                resumed.len(),
                MEDIA.len() - 1,
                "case {case:?}: expected the {} chunks after the first, got {}",
                MEDIA.len() - 1,
                resumed.len()
            );
        } else {
            assert_refused_as_expired(case, &response, &presented, &name);
        }
    }
}

/// RULE: the window belongs to the token and not to one position of the log — every cursor a
/// read handed out is refused once its own window has closed, including the cursor at the end
/// of the log, which inside its window resumes with an empty payload rather than a refusal.
#[tokio::test]
async fn every_cursor_of_a_log_is_refused_once_its_own_window_has_closed() {
    let harness = Harness::new();
    let name = "token-window-cursors";
    let (arn, tokens) = seeded_stream(&harness, name).await;

    // Rows differ along WHICH cursor of the log the presented token names: the first chunk's,
    // one between the ends, and the one handed out with the last chunk — which resumes at the
    // end of the log, where a session that delivered everything stops.
    let cursors: &[(&str, usize)] = &[
        ("the first chunk's cursor", 0),
        ("a cursor between the ends", 1),
        ("the cursor at the end of the log", MEDIA.len() - 1),
    ];
    let addressings: &[(&str, &str)] = &[("by name", name), ("by ARN", arn.as_str())];

    for (cursor_case, cursor) in cursors.iter().copied() {
        // Inside its window, this cursor is served — the last one with an empty payload.
        let live = tokens[cursor].clone();
        let served = harness
            .get_media(
                &serde_json::json!({ "StreamName": name }),
                selector(&live),
            )
            .await;
        assert_eq!(
            status(&served),
            200,
            "case {cursor_case:?} inside its window: expected HTTP 200, got {} ({}) {:?}",
            status(&served),
            error_code(&served),
            json(&served)
        );
        assert_eq!(
            served.body().is_empty(),
            cursor + 1 >= MEDIA.len(),
            "case {cursor_case:?} inside its window: expected {} payload, got {} byte(s)",
            if cursor + 1 >= MEDIA.len() {
                "an empty"
            } else {
                "a non-empty"
            },
            served.body().len()
        );

        // And past it, refused — whichever identifier form addresses the stream.
        let expired = minted_earlier(&harness, &arn, &live, media::state::CONTINUATION_TOKEN_LIFETIME);
        for (addressing_case, identifier) in addressings.iter().copied() {
            let case = format!("{cursor_case}, addressed {addressing_case}");
            let addressing = if identifier == name {
                serde_json::json!({ "StreamName": identifier })
            } else {
                serde_json::json!({ "StreamARN": identifier })
            };
            let response = harness.get_media(&addressing, selector(&expired)).await;
            assert_refused_as_expired(&case, &response, &expired, identifier);
        }
    }
}

/// RULE: a token whose window has closed is never handed out again — a later read of the same
/// position mints a fresh credential, which is current and resumes there.
#[tokio::test]
async fn a_read_past_a_cursors_window_mints_a_fresh_token_for_that_position() {
    let harness = Harness::new();
    let name = "token-window-reminted";
    let (arn, tokens) = seeded_stream(&harness, name).await;

    // The cursor handed out with the first chunk, moved past its own window.
    let expired = minted_earlier(
        &harness,
        &arn,
        &tokens[0],
        media::state::CONTINUATION_TOKEN_LIFETIME,
    );

    // Reading the same log again hands out the cursor for that same position: it must not be
    // the dead one.
    let reread = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&reread),
        200,
        "case \"re-read the log\": expected HTTP 200, got {} ({})",
        status(&reread),
        error_code(&reread)
    );
    let minted: Vec<String> = split_payload("re-read the log", reread.body(), MEDIA)
        .iter()
        .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
        .collect();
    assert_ne!(
        minted[0], expired,
        "case \"re-read the log\": a cursor past its window must be re-minted, \
         got the expired token {expired:?} again"
    );

    // The fresh token resumes the read the dead one would have; the dead one is still
    // refused, so re-minting does not revive it.
    let resumed = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            selector(&minted[0]),
        )
        .await;
    assert_eq!(
        status(&resumed),
        200,
        "case \"the fresh cursor\": expected HTTP 200, got {} ({}) {:?}",
        status(&resumed),
        error_code(&resumed),
        json(&resumed)
    );
    split_payload("the fresh cursor", resumed.body(), &MEDIA[1..]);

    let refused = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            selector(&expired),
        )
        .await;
    assert_refused_as_expired("the expired cursor after a re-read", &refused, &expired, name);
}
