// SPDX-License-Identifier: CC0-1.0

//! The continuation token a `GetMedia` session hands back, and the WINDOW it may be
//! presented in.
//!
//! A token names the position one stream's media log resumes at. It is not a value a caller
//! composes: this service mints it and hands it to the client in the chunk framing
//! ("AWS_KINESISVIDEO_CONTINUATION_TOKEN … you can use this continuation token in your next
//! request to get the next chunk where the last request terminated"), and the client presents
//! it back as `StartSelector$ContinuationToken`. So it is a RESUMPTION CREDENTIAL, and the
//! read plane declares the class a credential that is no longer current is refused with:
//! `NotAuthorizedException` (HTTP 401), "The caller is not authorized to perform an operation
//! on the given stream, or the token has expired"
//! (`smithy_query(query="shape", shape="NotAuthorizedException", model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`).
//!
//! A credential with an expiry has to state WHEN it was issued, so the token's own text
//! carries the instant it was minted beside the log and the cursor it names
//! ([`continuation_token_text`]). That is what makes the window decidable from the token a
//! client holds, whatever the log's own cursors have done since it was handed out: a token
//! presented inside its window resumes where it was minted, and one presented after it is
//! refused with that class rather than quietly resuming or being read as text this service
//! cannot decode.
//!
//! Nothing here sleeps or polls, and no window is watched: the token states its own instant,
//! so whether it is still presentable is computed when it is presented
//! ([`MintedCursor::is_live_at`]).

use ::std::time::{Duration, SystemTime};

/// How long after it was minted a continuation token may be presented.
///
/// Kinesis Video Streams publishes no span for a `GetMedia` cursor itself, so this is the one
/// window this family DOES publish for a read it hands a resumption credential out for: the
/// default `Expires` of a streaming session over the same stream's archive — "The default is
/// 300 (5 minutes)" — stated once, there
/// ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::DEFAULT_SESSION_EXPIRES_SECS`]).
pub const CONTINUATION_TOKEN_LIFETIME: Duration = Duration::from_secs(
    ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::DEFAULT_SESSION_EXPIRES_SECS
        as u64,
);

/// The fixed head every continuation token this service mints carries.
const CONTINUATION_TOKEN_PREFIX: &str = "kvm";

/// The text of the cursor `cursor_id` of the log `stream_id`, minted at `minted_at`: the one
/// spelling of a continuation token, so what is minted and what is read back later cannot
/// drift apart. It satisfies the modelled `ContinuationToken` (`^[a-zA-Z0-9_\.\-]+$`,
/// 1..128).
///
/// `pub` because it is that one spelling: the store mints every token through it, and a suite
/// that needs the token a client would hold for a cursor minted at a stated instant asks for
/// it here rather than writing the text itself.
pub fn continuation_token_text(stream_id: u64, cursor_id: u64, minted_at: SystemTime) -> String {
    format!(
        "{CONTINUATION_TOKEN_PREFIX}-{stream_id}-{cursor_id}-{}",
        token_millis(minted_at)
    )
}

/// What one token of a given log says about itself: which cursor of that log it names and
/// when that cursor was minted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MintedCursor {
    /// The cursor id the log handed this token out under: one of the ids that log has
    /// minted, which is how a cursor of its own is told from text it never minted.
    pub cursor_id: u64,
    /// When it was minted, in milliseconds since the Unix epoch.
    minted_at_millis: u64,
}

impl MintedCursor {
    /// Whether this token may still be presented at `now`: its window runs from the instant
    /// it was minted and is [`CONTINUATION_TOKEN_LIFETIME`] long, so the last instant it is
    /// live at is the one before that span has passed.
    pub fn is_live_at(&self, now: SystemTime) -> bool {
        let lifetime = u64::try_from(CONTINUATION_TOKEN_LIFETIME.as_millis()).unwrap_or(u64::MAX);
        token_millis(now) < self.minted_at_millis.saturating_add(lifetime)
    }

    /// The text this same cursor of the log `stream_id` would read as had it been minted `by`
    /// earlier.
    ///
    /// The window runs from the mint instant and nothing sleeps for it, so this is how the
    /// state a client that paused between two reads would have found is reached without
    /// pausing ([`super::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::aged_continuation_cursor`]).
    pub fn minted_earlier(&self, stream_id: u64, by: Duration) -> String {
        format!(
            "{CONTINUATION_TOKEN_PREFIX}-{stream_id}-{}-{}",
            self.cursor_id,
            self.minted_at_millis
                .saturating_sub(u64::try_from(by.as_millis()).unwrap_or(u64::MAX))
        )
    }
}

/// What `token` says about itself, when it is one [`continuation_token_text`] would have
/// minted for the log `stream_id`; `None` for any other text, including a token minted for
/// another log of this store and a number written in another way than this service writes
/// one.
pub fn minted_cursor(token: &str, stream_id: u64) -> Option<MintedCursor> {
    let stated = token.strip_prefix(&format!("{CONTINUATION_TOKEN_PREFIX}-{stream_id}-"))?;
    let (cursor_id, minted_at_millis) = stated.split_once('-')?;
    Some(MintedCursor {
        cursor_id: decimal(cursor_id)?,
        minted_at_millis: decimal(minted_at_millis)?,
    })
}

/// The number `stated` spells, when it is written the one way this service writes a number
/// into a token: decimal digits, no sign and no leading zero, so one cursor has one spelling.
fn decimal(stated: &str) -> Option<u64> {
    let value: u64 = stated.parse().ok()?;
    (value.to_string() == stated).then_some(value)
}

/// `at` as whole milliseconds since the Unix epoch, through this service's one epoch
/// conversion ([`super::epoch_millis`]). An instant before the epoch — which no clock this
/// service reads reports — states as `0`, the earliest a token can say it was minted at.
fn token_millis(at: SystemTime) -> u64 {
    u64::try_from(super::epoch_millis(at)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant the cases are built around: a fixed point on the epoch clock, so no case
    /// depends on when it ran.
    const MINTED_AT_MILLIS: u64 = 1_700_000_000_000;

    fn at(millis: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
    }

    /// RULE: a token states the log, the cursor and the mint instant it was minted with, and
    /// reads back as exactly those for that log and as nothing at all for any other.
    #[test]
    fn a_minted_token_reads_back_as_the_cursor_of_the_log_it_was_minted_for() {
        // Rows differ along the log id, the cursor id and the mint instant, and span the
        // ends of each: the first log and cursor a store hands out, far larger ones, and the
        // epoch itself.
        let cases: &[(u64, u64, u64)] = &[
            (1, 1, MINTED_AT_MILLIS),
            (1, 2, 0),
            (7, 4_096, MINTED_AT_MILLIS + 999),
            (64, u64::from(u32::MAX), MINTED_AT_MILLIS),
        ];
        for (stream_id, cursor_id, minted_at_millis) in cases.iter().copied() {
            let case = format!("log {stream_id} cursor {cursor_id} at {minted_at_millis}");
            let token = continuation_token_text(stream_id, cursor_id, at(minted_at_millis));
            let read = minted_cursor(&token, stream_id).unwrap_or_else(|| {
                panic!("case {case:?}: {token:?} must read back as a cursor of log {stream_id}")
            });
            assert_eq!(
                read.cursor_id, cursor_id,
                "case {case:?}: expected cursor {cursor_id}, got {}",
                read.cursor_id
            );
            assert_eq!(
                read.minted_at_millis, minted_at_millis,
                "case {case:?}: expected the mint instant {minted_at_millis}, got {}",
                read.minted_at_millis
            );
            assert_eq!(
                minted_cursor(&token, stream_id.saturating_add(1)),
                None,
                "case {case:?}: {token:?} must name nothing in another log"
            );
        }
    }

    /// RULE: a token is presentable from the instant it was minted until its lifetime has
    /// passed, and not at or after that instant.
    #[test]
    fn a_token_is_live_until_its_lifetime_has_passed() {
        let lifetime = u64::try_from(CONTINUATION_TOKEN_LIFETIME.as_millis()).unwrap_or(u64::MAX);
        let token = continuation_token_text(3, 5, at(MINTED_AT_MILLIS));
        let read = minted_cursor(&token, 3).expect("a token this log minted");
        // Rows differ along how long after the mint instant the token is presented: the
        // instant itself, inside the window, the last millisecond of it, the first instant
        // past it, and far past it.
        let cases: &[(&str, u64, bool)] = &[
            ("at the mint instant", 0, true),
            ("half the window later", lifetime / 2, true),
            ("the last millisecond of the window", lifetime - 1, true),
            ("exactly one window later", lifetime, false),
            ("two windows later", lifetime.saturating_mul(2), false),
        ];
        for (case, after, live) in cases.iter().copied() {
            let now = at(MINTED_AT_MILLIS + after);
            assert_eq!(
                read.is_live_at(now),
                live,
                "case {case:?}: {after} ms after it was minted the token must be {}",
                if live { "live" } else { "expired" }
            );
        }
    }

    /// RULE: ageing a token moves only the instant it says it was minted at — the log and the
    /// cursor it names are the ones it was minted for — so a token aged by its whole lifetime
    /// is one that has just expired.
    #[test]
    fn ageing_a_token_moves_only_its_mint_instant() {
        let now = at(MINTED_AT_MILLIS);
        let token = continuation_token_text(2, 9, now);
        let read = minted_cursor(&token, 2).expect("a token this log minted");
        // Rows differ along how far back the mint instant is moved, across the window's
        // boundary.
        for by in [
            Duration::ZERO,
            CONTINUATION_TOKEN_LIFETIME / 2,
            CONTINUATION_TOKEN_LIFETIME - Duration::from_millis(1),
            CONTINUATION_TOKEN_LIFETIME,
            CONTINUATION_TOKEN_LIFETIME * 2,
        ] {
            let case = format!("aged by {by:?}");
            let aged = read.minted_earlier(2, by);
            let aged_cursor = minted_cursor(&aged, 2)
                .unwrap_or_else(|| panic!("case {case:?}: {aged:?} must still name this cursor"));
            assert_eq!(
                aged_cursor.cursor_id, read.cursor_id,
                "case {case:?}: expected cursor {}, got {}",
                read.cursor_id, aged_cursor.cursor_id
            );
            assert_eq!(
                aged_cursor.is_live_at(now),
                by < CONTINUATION_TOKEN_LIFETIME,
                "case {case:?}: a token minted {by:?} ago must be {}",
                if by < CONTINUATION_TOKEN_LIFETIME {
                    "live"
                } else {
                    "expired"
                }
            );
        }
    }

    /// RULE: text this service did not mint names no cursor, whatever it carries.
    #[test]
    fn text_this_service_did_not_mint_names_no_cursor() {
        // Rows span the ways a presented value can fail to be a token of log 1: another
        // log's, a shape from before the mint instant was part of a token, a signed or
        // zero-padded number, an empty field, and arbitrary text.
        let cases: &[(&str, &str)] = &[
            ("another log's token", "kvm-2-1-1700000000000"),
            ("no mint instant", "kvm-1-1"),
            ("a negative mint instant", "kvm-1-1--1"),
            ("a zero-padded cursor id", "kvm-1-01-1700000000000"),
            ("a zero-padded mint instant", "kvm-1-1-01700000000000"),
            ("an empty cursor id", "kvm-1--1700000000000"),
            ("a further field", "kvm-1-1-1700000000000-1"),
            ("another service's prefix", "kvs-1-1-1700000000000"),
            ("arbitrary text", "bogus-token-000"),
            ("nothing at all", ""),
        ];
        for (case, token) in cases.iter().copied() {
            assert_eq!(
                minted_cursor(token, 1),
                None,
                "case {case:?}: {token:?} must name no cursor of log 1"
            );
        }
    }
}
