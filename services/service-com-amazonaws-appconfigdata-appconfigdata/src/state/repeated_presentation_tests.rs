// SPDX-License-Identifier: CC0-1.0

//! What answering a poll does to the token that answered it.
//!
//! RULE: answering a poll does not use a configuration token up. The successor a served
//! poll mints is the token the next poll SHOULD present, while the token that was
//! presented keeps resolving to its own entry — and so to the same session state, with the
//! same configuration still to serve — for the whole of its own lifetime, however many
//! polls it has already answered and however far the rotation has moved on past it. The
//! one thing that stops a token resolving is that lifetime running out, which is the only
//! bound the model states on it.
//!
//! Driven against this store's own API, because the store is where that rule is decided:
//! what the rotation step of `crate::ops::get_latest_configuration` does with the
//! presented token is RECORD its use
//! ([`ComAmazonawsAppconfigdataAppconfigdataState::record_poll`]) while minting the
//! successor, and the verdict a presented token earns comes from one place
//! ([`ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`]). The rows below walk
//! that step exactly as the handler takes it, so a store that retired the presented token
//! instead of recording it would fail them. The same rule stated end to end over HTTP —
//! the 200, the payload, the version label and the poll headers a re-presented token is
//! answered with — is `tests/all/token_validation_and_lifetime.rs` and
//! `tests/all/next_poll_token_poll_rate.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::*;

/// Where in the token's own lifetime a re-presentation falls.
///
/// A token is usable until its lifetime runs out and not a moment before, so the rule is
/// asserted at the instant of the poll that preceded the re-presentation, in the middle of
/// the lifetime, and on its last second.
#[derive(Debug, Clone, Copy)]
enum PresentedAt {
    /// The same instant the poll before it was served at.
    AtOnce,
    /// Half way through the lifetime of the token under test.
    HalfWayThrough,
    /// One second before that lifetime runs out.
    OnItsLastSecond,
}

impl PresentedAt {
    /// The instant a re-presentation of a token minted at `minted_at` is made at.
    fn instant(self, minted_at: SystemTime) -> SystemTime {
        match self {
            Self::AtOnce => minted_at,
            Self::HalfWayThrough => minted_at + TOKEN_LIFETIME / 2,
            Self::OnItsLastSecond => minted_at + TOKEN_LIFETIME - Duration::from_secs(1),
        }
    }
}

/// One poll chain of one session, with one of its tokens presented again after the chain
/// has been walked as far as the row says.
///
/// The rows differ along what the rule generalises over: how deep in the chain the
/// re-presented token sits, how far the chain has been walked PAST it, how many times it is
/// presented again, where in its own lifetime those presentations fall, and the form, size
/// and media type of the configuration the chain is serving.
struct ReuseRow {
    name: &'static str,
    /// How many polls of the chain are served before the token under test is reached: 0 is
    /// the token the session was STARTED with, which has been served nothing.
    depth: usize,
    /// How many further polls the chain is walked after the token under test answered its
    /// own first poll.
    walk_past: usize,
    /// How many times the token under test is presented again.
    replays: usize,
    presented_at: PresentedAt,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
    version: &'static str,
}

const REUSE_ROWS: &[ReuseRow] = &[
    ReuseRow {
        name: "the token the session was started with, presented again at once",
        depth: 0,
        walk_past: 0,
        replays: 2,
        presented_at: PresentedAt::AtOnce,
        content: br#"{"feature":"on"}"#,
        content_type: "application/json",
        version_label: Some("release-1"),
        version: "1",
    },
    ReuseRow {
        name: "the initial token, presented again mid-lifetime after the chain moved on",
        depth: 0,
        walk_past: 2,
        replays: 3,
        presented_at: PresentedAt::HalfWayThrough,
        content: b"on",
        content_type: "text/plain",
        version_label: None,
        version: "2",
    },
    ReuseRow {
        name: "a token one poll into the chain, a non-utf8 blob",
        depth: 1,
        walk_past: 0,
        replays: 2,
        presented_at: PresentedAt::AtOnce,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        version_label: Some("binary-1"),
        version: "3",
    },
    ReuseRow {
        name: "a token two polls in, superseded by a later poll, on its last second",
        depth: 2,
        walk_past: 1,
        replays: 5,
        presented_at: PresentedAt::OnItsLastSecond,
        content: b"tier: one\nextra: 2\n",
        content_type: "application/x-yaml",
        version_label: Some("release-2"),
        version: "4",
    },
    ReuseRow {
        name: "a one-byte configuration, presented five times far behind the chain",
        depth: 1,
        walk_past: 3,
        replays: 5,
        presented_at: PresentedAt::HalfWayThrough,
        content: b"1",
        content_type: "text/plain",
        version_label: None,
        version: "5",
    },
    ReuseRow {
        name: "a token three polls in, presented again once on its last second",
        depth: 3,
        walk_past: 0,
        replays: 1,
        presented_at: PresentedAt::OnItsLastSecond,
        content: br#"{"feature":"off"}"#,
        content_type: "application/json",
        version_label: Some("release-3"),
        version: "6",
    },
];

/// What one served poll leaves behind: the successor it minted, and whether it had content
/// to serve (the session it answered for did not already hold the configuration in force).
struct Served {
    successor: String,
    had_content: bool,
}

/// What a presented token is worth to the store, flattened so a row can name it.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Usable,
    Expired,
    Unrecognised,
}

fn verdict_of(
    store: &ComAmazonawsAppconfigdataAppconfigdataState,
    token: &str,
    now: SystemTime,
) -> Verdict {
    match store.lookup_token(token, now) {
        TokenLookup::Usable(_) => Verdict::Usable,
        TokenLookup::Expired => Verdict::Expired,
        TokenLookup::Unrecognised => Verdict::Unrecognised,
    }
}

/// The rotation a served poll performs, exactly as `crate::ops::get_latest_configuration`
/// takes it: resolve the presented token through the store's own verdict, record that it
/// answered a poll, and store the successor carrying the configuration just served.
fn serve_a_poll(
    store: &mut ComAmazonawsAppconfigdataAppconfigdataState,
    token: &str,
    deployed: &Arc<ServedConfiguration>,
    now: SystemTime,
    case: &str,
) -> Served {
    let session = match store.lookup_token(token, now) {
        TokenLookup::Usable(session) => session.clone(),
        other => panic!(
            "case {case}: the presented token must resolve to its session, got {other:?}"
        ),
    };
    let had_content = !session.already_holds(deployed);
    store.record_poll(token, now);
    let mut next = session;
    next.last_served = Some(Arc::clone(deployed));
    next.bound_configuration = Some(Arc::clone(deployed));
    next.minted_by_poll_at = Some(now);
    Served {
        successor: store.store_session(next, now),
        had_content,
    }
}

/// THE RULE, over a set of positions in a poll chain: a token that has answered a poll is
/// answered again from the entry it names, for as long as its own lifetime runs, and every
/// presentation of it mints a successor of its own.
#[test]
fn answering_a_poll_does_not_use_a_configuration_token_up() {
    // A fixed instant, so no row's verdict turns on how fast the host ran the call before
    // it: every instant below is derived from this one.
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);

    for row in REUSE_ROWS {
        let name = row.name;
        let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
        let deployed = Arc::new(ServedConfiguration {
            content: row.content.to_vec(),
            content_type: row.content_type.to_string(),
            version_label: row.version_label.map(ToString::to_string),
            version: row.version.to_string(),
        });

        let rollout_bucket = store.mint_rollout_bucket(base);
        let mut token = store.start_session(
            "my-application",
            "my-environment",
            "my-profile",
            ResolvedTriple::new("application-id", "environment-id", "profile-id"),
            None,
            Some(Arc::clone(&deployed)),
            rollout_bucket,
            base,
        );
        let mut seen = vec![token.clone()];

        // Walk the chain to the token under test, following the rotation each poll hands
        // back — which is what a client that replaces its token every poll does.
        for _ in 0..row.depth {
            token = serve_a_poll(&mut store, &token, &deployed, base, name).successor;
            seen.push(token.clone());
        }
        let under_test = token;

        // Its own first poll. A token no poll has minted has been served nothing, so that
        // poll has content to serve; a token a poll minted carries the version that poll
        // served, so it has not.
        let first = serve_a_poll(&mut store, &under_test, &deployed, base, name);
        assert_eq!(
            first.had_content,
            row.depth == 0,
            "case {name}: the first poll of the token under test expected content served = \
             {}, got {}",
            row.depth == 0,
            first.had_content
        );
        seen.push(first.successor.clone());

        // Walk the chain PAST it, so the rotation has moved on from the token about to be
        // presented again.
        let mut walking = first.successor.clone();
        for _ in 0..row.walk_past {
            walking = serve_a_poll(&mut store, &walking, &deployed, base, name).successor;
            seen.push(walking.clone());
        }

        let minted_at = store
            .session(&under_test)
            .unwrap_or_else(|| panic!("case {name}: the store holds the token under test"))
            .minted_at;
        let at = row.presented_at.instant(minted_at);

        for replay in 1..=row.replays {
            let verdict = verdict_of(&store, &under_test, at);
            assert_eq!(
                verdict,
                Verdict::Usable,
                "case {name}: presentation {replay} of the token under test expected \
                 {:?}, got {verdict:?}",
                Verdict::Usable
            );

            let again = serve_a_poll(&mut store, &under_test, &deployed, at, name);
            assert_eq!(
                again.had_content, first.had_content,
                "case {name}: presentation {replay} expected the answer the token's own \
                 entry describes (content served = {}), got {}",
                first.had_content, again.had_content
            );
            assert!(
                !seen.contains(&again.successor),
                "case {name}: presentation {replay} must mint a successor of its own, got \
                 {} back",
                again.successor
            );
            let successor_verdict = verdict_of(&store, &again.successor, at);
            assert_eq!(
                successor_verdict,
                Verdict::Usable,
                "case {name}: the successor presentation {replay} minted expected {:?}, got \
                 {successor_verdict:?}",
                Verdict::Usable
            );
            seen.push(again.successor);

            // The use IS recorded — it is what orders eviction at the store's cap — and
            // recording it retires nothing.
            let entry = store
                .session(&under_test)
                .unwrap_or_else(|| panic!("case {name}: the store holds the token under test"));
            assert!(
                entry.has_served_a_poll(),
                "case {name}: presentation {replay} must be recorded on the entry the \
                 presented token names"
            );
            assert_eq!(
                entry.last_used_at,
                Some(at),
                "case {name}: presentation {replay} expected the use recorded at the \
                 instant it was served, got {:?}",
                entry.last_used_at
            );
        }

        // The one thing that stops the token resolving: its own lifetime running out.
        let ran_out = minted_at + TOKEN_LIFETIME;
        let verdict = verdict_of(&store, &under_test, ran_out);
        assert_eq!(
            verdict,
            Verdict::Expired,
            "case {name}: the token expected {:?} once its lifetime has run out, got \
             {verdict:?}",
            Verdict::Expired
        );
    }
}
