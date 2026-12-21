Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: e5c7f08f87808701e98031e7f0ae9dcd7736e18e

# The "a challenge password serves only while its connector is ACTIVE" rule has a third copy in the SCEP enrolment, contradicting state.rs's "ONE place" claim

_Filed: 2026-12-17T14:09:05Z_
_Operation: GetChallengePassword | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e5c7f08f87808701e98031e7f0ae9dcd7736e18e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` owns a single accessor for the composition "the stored challenge, but only while its owning connector is serving" (`ComAmazonawsPcaconnectorscepPcaconnectorscepState::servable_challenge`) and documents it as the ONE place that composition lives, naming exactly two askers: the read that hands a stored password back (`GetChallengePassword`) and the create whose `ClientToken` retry answers with the challenge it already minted (`CreateChallenge`).

The SCEP enrolment's password check (`service::scep::enrolment::authenticated`) is a THIRD asker of the same question and re-composes it by hand — `connector_addressed(..).filter(|connector| connector.is_active())`, then a scan of that connector's `challenges` — instead of reaching the accessor that holds the rule. Its own doc names the very same rule and asserts agreement with those two control-plane callers, so the crate states the rule in one place and then spells it again in a second, where the two copies can drift: widening or narrowing the status set a password may be served under (for example to admit a connector still `CREATING`) has to be made in `servable_challenge` and in `authenticated`, and making it in one leaves the control plane and the enrolment answering the same question two ways.

This is NOT the gap the fixed issue `20261211T040519Z-pca-connector-scep-getchallengepassword-maintainability` closed. That issue hoisted the two OPS-LEVEL copies into `servable_challenge` and explicitly scoped its census to "ops-level uses"; the copy cited here lives in `src/service/scep/enrolment.rs`, which that census did not cover and which the fix left re-composing the rule.

Fix shape: give the state struct one accessor for "a connector of this address that may serve" / "this connector's servable challenges" (the same primitive `servable_challenge` is built from) and have both `servable_challenge` and `authenticated` go through it. Every response and every existing test stays exactly as it is — the copies agree today, so routing them through one accessor changes no answer.

## Evidence

Copy 1 (the declared single place) — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:654-678:
```
    /// The challenge `challenge_arn` names while it can still be handed out: the record
    /// [`Self::challenge`] resolves, but only while the connector it hangs off
    /// ([`Self::owning_connector`]) is in the one status that lets it authenticate a
    /// certificate request with that password ([`StoredConnector::is_active`]).
    ///
    /// This is the ONE place that composition lives, so the status set a password may be
    /// served under is stated once: both the read that hands a stored password back and the
    /// create whose `ClientToken` retry answers with the challenge it already minted ask this
    /// question here, and neither can drift off the other.
    ...
    pub fn servable_challenge(
        &self,
        region: &str,
        challenge_arn: &str,
    ) -> Option<&StoredChallenge> {
        self.owning_connector(region, challenge_arn)
            .filter(|connector| connector.is_active())?
            .challenges
            .get(challenge_arn)
    }
```

Copy 2 (the third asker, re-composing it) — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:303-337:
```
/// The connector also has to be SERVING at this instant, which is read from the record under
/// the same lock the password is read with rather than carried in from an earlier read: a
/// stored password authenticates a request only while the connector that owns it is in the one
/// status that lets it serve one, which is the precondition the control plane's reader of the
/// same password ([`crate::ops::get_challenge_password`]) and the sibling that MINTS one
/// ([`crate::ops::create_challenge`]) hold a caller to.
fn authenticated<Eng: Send + Sync + 'static>(
...
    let Some(connector) = store
        .connector_addressed(addressed)
        .filter(|connector| connector.is_active())
    else {
        return Authentication::Refused;
    };
    let matched = connector.challenges.values().any(|challenge| {
```

The two call sites that DO go through the accessor, for contrast:
* services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/get_challenge_password.rs:180-182 — `let stored = store\n            .servable_challenge(&region, &input.challenge_arn)\n            .ok_or_else(|| not_found(&input.challenge_arn))?;`
* services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:240-245 — `|arn| {\n                store\n                    .servable_challenge(&region, arn)\n                    .map(crate::state::StoredChallenge::to_challenge)\n            },`

Why the earlier fixed issue does not cover this site — 20261211T040519Z-pca-connector-scep-getchallengepassword-maintainability, "Steps to Reproduce" step 3: "Grep the crate for `is_active`: `src/state.rs:470` defines it; the only ops-level uses are the two compositions above plus `create_challenge.rs:297`" — the census was ops-level, and `enrolment.rs`'s copy (added by the earlier fixed issues 20261208T091518Z / 20261210T090708Z, "SCEP enrolment authenticates a stored challenge password without re-checking that the connector is still serving") was not in it.

Test coverage that pins both sides and must stay green unchanged:
* tests/all/servable_challenge_agreement.rs:3-12 — "The two operations that may hand a stored challenge password out answer ONE question. ... that is a single property of the store (`ComAmazonawsPcaconnectorscepPcaconnectorscepState::servable_challenge`), not a precondition each caller composes for itself." (and line 120 asserts the accessor directly: `store.servable_challenge(region, challenge_arn).is_some()`).
* tests/all/challenge_password_connector_state.rs — the `GetChallengePassword` side while the owning connector is `DELETING` or gone.
* src/service/scep/enrolment.rs:699-700 — `#[test] fn a_stored_password_authenticates_only_while_its_connector_is_serving()`, the enrolment side.

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:658-662 — the crate asserts `servable_challenge` is "the ONE place that composition lives" and names exactly two askers.
2. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:325-337 — a third asker composes the same rule itself as `connector_addressed(..).filter(|c| c.is_active())` plus a scan of `connector.challenges`.
3. Read enrolment.rs:303-311 — that function's own doc names the same precondition and claims it is the one `get_challenge_password` and `create_challenge` hold a caller to, yet it never calls `servable_challenge`.
4. Grep the crate for `is_active()`: `src/state.rs` (definition and `servable_challenge`), `src/ops/create_challenge.rs:295`, `src/service/scep.rs:216` and `src/service/scep/enrolment.rs:327` — no single accessor answers "this connector may serve" for the enrolment path.
5. Confirm the drift surface: change the serving predicate in `servable_challenge` only (e.g. also admit a connector still `CREATING`) and `GetChallengePassword` / `CreateChallenge`'s replay start handing the password out while the SCEP enrolment still refuses it, with tests/all/servable_challenge_agreement.rs and enrolment.rs's own test each exercising only one side of the change.
