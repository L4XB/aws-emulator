Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 4693765c3209b896c6889f876b336412be15c6ea

# The rotation's second token lookup is asked with the poll's frozen instant, so a token swept for expiry WHILE the poll reads the control plane is refused "Corrupted" although the poll's own first lookup found it usable

_Filed: 2026-12-09T17:29:25Z_
_Operation: GetLatestConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4693765c3209b896c6889f876b336412be15c6ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetLatestConfiguration::handle` reads the clock ONCE (`let now = std::time::SystemTime::now();`, get_latest_configuration.rs:307) and uses that one instant for both lookups of the presented token: the one in STEP 1 that decides the poll may be served, and the one in STEP 4 that re-checks the token under the guard the rotation is recorded under.

STEP 4's stated purpose is to catch the entry being reclaimed while the handler read the AppConfig control plane with no guard of this store held, and to answer such a token "as the token it is rather than as a value this service never minted". With the instant frozen, it cannot do that for the case it names. The sweep that reclaims an entry (`reclaim_sessions`) is performed by ANOTHER caller at that caller's own, LATER instant, and it only drops an entry whose lifetime has run out by then. So for the sweep to happen inside the window, the token's `expires_at` must lie strictly between this poll's frozen `now` and the sweeping caller's instant. `reclaim_sessions` records the reclaimed token's own `expires_at`, and STEP 4 then asks `lookup_token(&token, now)` with the STALE `now`:

* `self.sessions.get(token)` -> `None` (the entry was swept);
* `reclaimed_token_has_expired(token, now)` -> `now >= expires_at` is FALSE, because the frozen `now` is still before the expiry;
* so the arm taken is `None => TokenLookup::Unrecognised`, and the handler answers `BadRequestException` with `Details.InvalidParameters.ConfigurationToken.Problem = "Corrupted"` / `Message = "Token not valid"`.

That is precisely the verdict the store documents as impossible: the same function, called with the same `now`, answered `Usable` a moment earlier in STEP 1, and the store's own doc states the two lookups "cannot disagree about it: a token whose entry is reclaimed between two of them is answered exactly as it was by the first". The client is told the token this service minted is a value it never minted, losing the rotation as well — neither of the two outcomes the crate's own rules allow (the first lookup's served poll, or the `Expired` verdict for a token whose lifetime has run out).

The existing in-flight test cannot observe this because it rewrites the entry's `expires_at` to 600 seconds BEFORE the sweep instant, i.e. before the parked poll's own reading of the clock, which puts `reclaimed_token_has_expired` on the true side; its helper doc states that choice explicitly.

## Evidence

CODE — one instant is read for the whole handler, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:307:
```
        let now = std::time::SystemTime::now();
```

CODE — STEP 4's stated purpose and the re-check that uses that stale instant, src/ops/get_latest_configuration.rs:545-562:
```
        // The token is re-checked under the lock the poll is recorded under: the control
        // plane was read with no guard held, so the entry could have reached its expiry —
        // and been reclaimed by any other caller that stored a session — in between. It is
        // re-checked the SAME way, through the store's own verdict, so a token swept
        // inside that window is answered as the token it is rather than as a value this
        // service never minted
        // (`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`).
        let next_poll_configuration_token = {
            let mut state = state.lock();
            match state.lookup_token(&token, now) {
                crate::state::TokenLookup::Usable(_) => {}
                crate::state::TokenLookup::Expired => {
                    return Err(bad_configuration_token("Expired"))
                }
                crate::state::TokenLookup::Unrecognised => {
                    return Err(bad_configuration_token("Corrupted"))
                }
            }
```
(the FIRST lookup, with the same `now`, is src/ops/get_latest_configuration.rs:388-396 and answered `TokenLookup::Usable`.)

REPO SELF-CONTRADICTION — the invariant the stale instant breaks, src/state.rs:650-656:
```
    /// A token is bounded by TIME and by nothing else, and WHICH verdict an unusable one
    /// earns is a property of the TOKEN rather than of what the store still happens to
    /// hold ([`MAX_RECLAIMED_TOKENS`], [`Self::reclaimed_token_has_expired`]) — so every
    /// lookup that decides what to answer a presented token, under locks one call takes
    /// one at a time while the store keeps serving other callers, resolves it through
    /// this one function and they cannot disagree about it: a token whose entry is
    /// reclaimed between two of them is answered exactly as it was by the first.
```

CODE — why the stale instant lands on `Unrecognised`, src/state.rs:664-677 and :690-693:
```
    pub fn lookup_token(&self, token: &str, now: SystemTime) -> TokenLookup<'_> {
        match self.sessions.get(token) {
            Some(session) if now < session.expires_at => TokenLookup::Usable(session),
            Some(_) => TokenLookup::Expired,
            None if self.reclaimed_token_has_expired(token, now) => TokenLookup::Expired,
            None => TokenLookup::Unrecognised,
        }
    }
```
```
    pub fn reclaimed_token_has_expired(&self, token: &str, now: SystemTime) -> bool {
        self.reclaimed_tokens
            .get(token)
            .is_some_and(|expires_at| now >= *expires_at)
    }
```
with the doc above it, src/state.rs:683-687: "an entry this store reclaims leaves the expiry it carried behind ([`Self::reclaimed_tokens`]), so a token presented after its entry is gone is still answered as the token it is rather than as a value this service never minted."

CODE — the sweep runs at the OTHER caller's own, later instant and keeps the entry's own expiry, src/state.rs:727-735:
```
    fn reclaim_sessions(&mut self, now: SystemTime) {
        let mut reclaimed: Vec<(String, SystemTime)> = Vec::new();
        self.sessions.retain(|token, session| {
            let usable = now < session.expires_at;
            if !usable {
                reclaimed.push((token.clone(), session.expires_at));
            }
            usable
        });
```

TEST COVERAGE — the one test for this exact window cannot reach it, because it moves the expiry to BEFORE the parked poll's own clock reading: tests/all/token_validation_and_lifetime.rs:1010-1014 and :1016-1028:
```
/// already in flight: that poll read the clock before this call, and what the case is
/// about is a token whose lifetime had run out by the poll's OWN reading of it, so the
/// instant has to sit before any reading a dispatch in progress can have taken. It is a
/// margin, never a measurement — no verdict turns on its size.
const RAN_OUT_SINCE: Duration = Duration::from_secs(600);
```
```
fn expire_in_store(... ) {
    store
        .sessions
        .get_mut(token)
        ...
        .expires_at = now - RAN_OUT_SINCE;
}
```
used by tests/all/token_validation_and_lifetime.rs:1256-1266 inside `a_token_swept_while_its_own_poll_is_in_flight_is_still_expired` (:1193), which therefore pins only the case where the expiry precedes the poll's `now`.

## Steps to Reproduce

1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/token_validation_and_lifetime.rs / configuration_session_poll.rs::Emulator does) and deploy a hosted configuration into an (application, environment, profile) triple.
2. Call StartConfigurationSession over that triple and keep the InitialConfigurationToken T.
3. Park a poll exactly where the existing in-flight test parks it: take the AppConfig control-plane store's lock on the test thread, then dispatch GetLatestConfiguration?configuration_token=T on another thread. The poll's STEP 1 lookup runs with now = t0 and answers TokenLookup::Usable; the poll then blocks on the control-plane read.
4. Now move T's entry expiry to an instant strictly AFTER t0 (e.g. `store.sessions.get_mut(T).unwrap().expires_at = t0 + Duration::from_millis(50)`) instead of before it as `expire_in_store` does, wait past that instant, and have any other caller store a session (StartConfigurationSession, or a poll of another session) so state.rs:632 -> reclaim_sessions sweeps T's entry and records `reclaimed_tokens[T] = t0 + 50ms`.
5. Release the control-plane lock and read the parked poll's answer. Observed: 400 BadRequestException with Details.InvalidParameters.ConfigurationToken.Problem = "Corrupted" and Message "Token not valid", because STEP 4 asks `lookup_token(T, t0)` and `reclaimed_token_has_expired(T, t0)` is false (t0 < t0+50ms), so the `None => TokenLookup::Unrecognised` arm is taken. Expected, per src/state.rs:650-656 and the STEP 4 comment at get_latest_configuration.rs:545-551: the verdict the first lookup reached for the very same token, or the `Expired` verdict for a token this service minted whose lifetime has run out — never the `Corrupted` one reserved for a value it never minted.
