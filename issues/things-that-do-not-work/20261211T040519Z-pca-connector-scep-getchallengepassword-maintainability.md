Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 5ffe127179322c2a1c0492c00c002864cc4fbff8

# Hoist the "challenge usable only while its owning connector is ACTIVE" composition into one state accessor

_Filed: 2026-12-11T04:05:19Z_
_Operation: GetChallengePassword | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5ffe127179322c2a1c0492c00c002864cc4fbff8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states ONE rule — a stored challenge can be handed out only while the connector it hangs off is in the `ACTIVE` status — but composes that rule twice, by hand, in two different handlers, each spelling it a different way out of different state accessors:

* `GetChallengePassword` resolves the owning connector through `ComAmazonawsPcaconnectorscepPcaconnectorscepState::owning_connector`, tests `is_active`, and then filters the challenge lookup by that boolean.
* `CreateChallenge`'s `ClientToken` replay predicate resolves the challenge FIRST and then re-resolves its connector through `ComAmazonawsPcaconnectorscepPcaconnectorscepState::connector` keyed off the stored `connector_arn`, testing the same `is_active`.

Both compute exactly "the challenge stored under this ARN in this Region, but only while its owning connector is serving". The state module already owns every primitive involved (`challenge`, `connector`, `owning_connector`, `StoredConnector::is_active`) but owns no composition of them, so the rule itself lives in the handlers in two copies that can drift: a change to the status set that may serve a password (say, to also admit a connector still `CREATING`, or to exclude one in another status) has to be made in both places, and making it in one leaves the reader and the retry answering the same question two ways.

Fix shape: one accessor on the state struct (e.g. `fn servable_challenge(&self, region: &str, challenge_arn: &str) -> Option<&StoredChallenge>`) that both call sites use. Every response and every existing test stays exactly as it is — the two copies agree today, so hoisting them changes no answer.

## Evidence

Copy 1 — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/get_challenge_password.rs:177-183:
```
        let serving = store
            .owning_connector(&region, &input.challenge_arn)
            .is_some_and(crate::state::StoredConnector::is_active);
        let stored = store
            .challenge(&region, &input.challenge_arn)
            .filter(|_| serving)
            .ok_or_else(|| not_found(&input.challenge_arn))?;
```

Copy 2 — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:237-246:
```
            |arn| {
                store
                    .challenge(&region, arn)
                    .filter(|challenge| {
                        store
                            .connector(&region, &challenge.connector_arn)
                            .is_some_and(crate::state::StoredConnector::is_active)
                    })
                    .map(crate::state::StoredChallenge::to_challenge)
            },
```

The crate asserts the two ARE one rule. get_challenge_password.rs:172-174: "The same rule the sibling that MINTS a password holds a caller to (`create_challenge.rs`), through the same helper; this reader states it as the modelled 404". The test header repeats it — tests/all/challenge_password_connector_state.rs:13-15: "That is the SAME precondition the sibling that MINTS a password holds a caller to, so the password cannot be reached through the reader after the create has begun refusing it."

The state module deliberately stops short of the composition — src/state.rs:645-647 (`owning_connector`): "`Some` as soon as that connector exists in `region`, even when the challenge segment names no stored challenge, so a caller that needs the resource itself to exist asks for it ([`Self::tags_of`], [`Self::challenge`]) rather than inferring it from here." — so each handler re-derives it.

Test coverage that pins both copies and must stay green unchanged: tests/all/challenge_password_connector_state.rs (the `GetChallengePassword` side: 404 `ResourceNotFoundException` with `ResourceType` `Challenge` while the owning connector is `DELETING` or gone, metadata and the connector still reported) and tests/all/challenge_client_token.rs (the `CreateChallenge` replay side: "an idempotency token answers with the resource the call carrying it created only while ... the connector it lives under is in the one status that lets it serve", lines 6-10).

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/get_challenge_password.rs:177-183 — the rule composed as `owning_connector(..).is_some_and(is_active)` then `challenge(..).filter(|_| serving)`.
2. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:237-246 — the same rule composed as `challenge(..).filter(|c| connector(&region, &c.connector_arn).is_some_and(is_active))`.
3. Grep the crate for `is_active`: `src/state.rs:470` defines it; the only ops-level uses are the two compositions above plus `create_challenge.rs:297` (the precondition on the connector the create names). No single state accessor answers "the servable challenge under this ARN".
4. Confirm the drift surface: change the serving predicate in only one of the two sites (e.g. accept a connector in transition) and the reader and the token retry disagree about whether the same challenge can be handed out, with both tests above still exercising only one side of the change.
