Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 9f6d94bba048dd0c31b5bb633a96c52ec5e7dcae

# A configuration token is accepted for unlimited calls, so a session can be polled at any rate however short its negotiated RequiredMinimumPollIntervalInSeconds

_Filed: 2026-12-08T04:22:02Z_
_Operation: GetLatestConfiguration | Class: validation_

> _Note: this issue was identified against the code base at commit `9f6d94bba048dd0c31b5bb633a96c52ec5e7dcae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states two rules about a configuration token: it is valid for ONE call to GetLatestConfiguration, and the successor the response hands back MUST be the token the next call presents; a session's RequiredMinimumPollIntervalInSeconds additionally forbids the client that established the session from calling GetLatestConfiguration more frequently than the interval it set.

The handler enforces neither. `lookup_token` refuses a token only on its own 24-hour expiry, so the SAME token is served 200 with a fresh successor an unbounded number of times (`record_token_use` explicitly "changes no verdict"). And the poll floor is enforced only on a token that carries `minted_by_poll_at` — i.e. only on the successor a served poll minted. The token a session was STARTED with carries no such instant, and a token that has already served one poll keeps the instant it was minted at, so:

* a client holding the InitialConfigurationToken of a session that negotiated `RequiredMinimumPollIntervalInSeconds = 86400` can call GetLatestConfiguration in a tight loop and every call is answered 200 with the full configuration payload — the exact thing the member doc says a session constraint prevents;
* any token whose own interval has already elapsed may likewise be presented at an unlimited rate for the rest of its 24-hour lifetime.

So the modelled refusal the crate already builds for this case (`BadRequestException` with `Details.InvalidParameters.ConfigurationToken.Problem = "PollIntervalNotSatisfied"`) is never reached for the tokens a client is most likely to re-present, and a token the model says is spent is accepted as if it were fresh. Both symptoms are the same defect: usability of a token is decided on time alone, never on the call it has already served.

The handler's own comment states the rule it then does not implement — it says the floor "bounds the RATE a session is polled at" while the code it introduces bounds only one token of that session's chain.

## Evidence

SMITHY — GetLatestConfiguration operation doc (smithy_query query="doc" shape="GetLatestConfiguration"): "Each configuration token is only valid for one call to GetLatestConfiguration. The GetLatestConfiguration response includes a NextPollConfigurationToken that should always replace the token used for the just-completed call in preparation for the next one."

SMITHY — GetLatestConfigurationRequest$ConfigurationToken: "Note that every call to GetLatestConfiguration will return a new ConfigurationToken (NextPollConfigurationToken in the response) and must be provided to subsequent GetLatestConfiguration API calls." ... "This token should only be used once."

SMITHY — StartConfigurationSessionRequest$RequiredMinimumPollIntervalInSeconds: "Sets a constraint on a session. If you specify a value of, for example, 60 seconds, then the client that established the session can't call GetLatestConfiguration more frequently than every 60 seconds."

CODE — the only thing that unseats a token, services/service-com-amazonaws-appconfigdata-appconfigdata/src/state.rs:642-656:
```
    pub fn lookup_token(&self, token: &str, now: SystemTime) -> TokenLookup<'_> {
        match self.sessions.get(token) {
            // The entry is held and the token's own lifetime is still running: it may be
            // used, and the session it resolves to is what the call is answered from.
            Some(session) if now < session.expires_at => TokenLookup::Usable(session),
```
and src/state.rs:680-689: "Record that `token` served a poll at `now`. /// It stays usable until its own expiry — the model bounds a token by time, not by /// use — so this changes no verdict".

CODE — the floor is checked only for a token a poll minted, src/ops/get_latest_configuration.rs:415-425:
```
            if let (Some(minimum), Some(minted_by_poll_at)) =
                (required_minimum(&session), session.minted_by_poll_at)
            {
                ...
                if since_minted < minimum {
                    return Err(bad_configuration_token("PollIntervalNotSatisfied"));
                }
            }
```
with src/state.rs:242-243 recording that the session's own first token carries no such instant: "`None` for the token /// a session was STARTED with, which no poll minted."

REPO SELF-CONTRADICTION — the comment above that check claims the session-wide rule, src/ops/get_latest_configuration.rs:400-409: "The floor bounds the RATE a session is polled at, and it is realised on the token the rotation handed back ... so re-presenting a token the client still holds ... is served for the rest of that token's lifetime." The second half withdraws the first: with the initial token re-presented, the rate of GetLatestConfiguration calls against one session is unbounded.

TEST COVERAGE pinning the current behaviour (so the gap is deliberate, but its stated reason is the one the model text above contradicts) — tests/all/next_poll_token_poll_rate.rs:11-16: "The floor binds THAT token: the token the session was STARTED with was minted by no poll and is served whenever the client re-presents it, and a successor that has already served its poll stays serveable too. ... the obligation is on the rate a session is polled at, not on the configuration." and its assertion at tests/all/next_poll_token_poll_rate.rs:334-346, made INSIDE the negotiated interval:
```
        let replayed = emulator.get_latest_configuration(&initial).await;
        assert_eq!(
            replayed.status,
            200,
            "case {name}: re-presenting the token the session was started with expected 200, ...
```
plus tests/all/token_validation_and_lifetime.rs:294-300: "A token inside its lifetime is served however many polls it has already served".

## Steps to Reproduce

1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does) and deploy a hosted configuration into an (application, environment, profile) triple.
2. Call StartConfigurationSession over that triple with RequiredMinimumPollIntervalInSeconds = 86400. Keep the returned InitialConfigurationToken T1.
3. Call GetLatestConfiguration?configuration_token=T1. Observed: 200 with the deployed bytes, Next-Poll-Interval-In-Seconds: 86400 and a successor T2.
4. Call GetLatestConfiguration?configuration_token=T1 again immediately, and again in a loop. Observed: every call answers 200 with the full configuration payload and mints yet another successor (get_latest_configuration.rs:415-425 skips the floor because T1 has no minted_by_poll_at, and state.rs:642-656 still reports it Usable). Expected per the model: the token is "only valid for one call" and "the client that established the session can't call GetLatestConfiguration more frequently than every" 86400 seconds, i.e. the modelled BadRequestException the crate already builds as bad_configuration_token("PollIntervalNotSatisfied")/a spent-token refusal.
5. Call GetLatestConfiguration with T2 once the interval has elapsed (move Session::minted_by_poll_at back as tests/all/next_poll_token_poll_rate.rs::set_mint_instant does), then call it repeatedly with T2 again: every repeat is served 200, so the rate bound is absent for every token of the chain after its first acceptance.
