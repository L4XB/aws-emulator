Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: e9e52107eccfcd3e9cad1eb80894920a59ef33fb

# The "live bearer credential of this workspace" rule is implemented twice in state.rs, and the data plane runs both copies on one request

_Filed: 2026-12-18T03:42:13Z_
_Operation: CreateWorkspaceApiKey | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e9e52107eccfcd3e9cad1eb80894920a59ef33fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Workspace::holds_live_bearer_digest` and `Workspace::authorize_bearer_digest` decide the SAME question — is `digest` the digest of a live credential of this workspace: an API key whose `secondsToLive` has not run out, or a token of an ENABLED service account that has not expired — and each writes the rule out in full. The second one's own doc says it is deciding what the first one decides ("whether it is a live credential of it ([`Workspace::holds_live_bearer_digest`])"), yet it re-walks `api_keys` with the same `now < key.expires && same_token_digest(..)` test and re-walks `service_accounts` with the same `!account.disabled` / `now < token.expires` test instead of reading the single-homed predicate; its only extra effect is stamping `token.last_used`.

The two copies are not alternatives a reader can ignore: `workspace_api::serve` calls both on one request, first `holds_live_bearer_digest` (the read, taken before the workspace's status may be reported — the ordering the fixed issue 20261128T102152Z introduced) and then `authorize_bearer_digest` (the use, taken after the 503 gate). If the copies drift — a key kind admitted by one and not the other, an expiry boundary read as `<=` in one place — a caller passes the first gate and is refused 401 by the second after the status gate has already run, i.e. the very disclosure ordering that fix was made to prevent. A third partial copy of the same question sits in `ComAmazonawsGrafanaAwsgrafanacontrolplaneState::workspace_holding_bearer_token`, which answers it by calling `holds_live_bearer_digest`, showing the single-homed form is available.

The fix is to state the match once — e.g. a private helper that resolves a presented digest to the live credential it names — and have `authorize_bearer_digest` stamp `last_used` on what that helper found, leaving `holds_live_bearer_digest` as the read-only reading of the same helper. Every status, body and header stays exactly as it is today, and both call sites in `serve` keep their current order.

## Evidence

Copy 1 — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:905-915:
```
    pub fn holds_live_bearer_digest(&self, digest: &str, now: SystemTime) -> bool {
        self.api_keys
            .values()
            .any(|key| now < key.expires && same_token_digest(&key.token_digest, digest))
            || self.service_accounts.iter().any(|account| {
                !account.disabled
                    && account.tokens.iter().any(|token| {
                        now < token.expires && same_token_digest(&token.token_digest, digest)
                    })
            })
    }
```

Copy 2 — state.rs:927-947, under a doc (state.rs:917-926) that names the first copy as what it is deciding: "Authorize the bearer credential `digest` against this workspace: whether it is a live credential of it ([`Workspace::holds_live_bearer_digest`]), and — for a service-account token — the USE of it." / "Both expiries are read against `now` here, exactly as in the reading above, so neither decision depends on the record having been settled first.":
```
    pub fn authorize_bearer_digest(&mut self, digest: &str, now: SystemTime) -> bool {
        if self
            .api_keys
            .values()
            .any(|key| now < key.expires && same_token_digest(&key.token_digest, digest))
        {
            return true;
        }
        for account in &mut self.service_accounts {
            if account.disabled {
                continue;
            }
            for token in &mut account.tokens {
                if now < token.expires && same_token_digest(&token.token_digest, digest) {
                    token.last_used = Some(now);
                    return true;
                }
            }
        }
        false
    }
```

Both are run on one request — src/service/workspace_api.rs:318-339:
```
    if !workspace.holds_live_bearer_digest(&digest, now) {
        return json(401, UNAUTHORIZED);
    }
...
    // The credential authenticated above; this is the USE of it, which a
    // service-account token reports as its `lastUsedAt`.
    if !workspace.authorize_bearer_digest(&digest, now) {
        return json(401, UNAUTHORIZED);
    }
```

The single-homed form already exists for the third caller — state.rs:1229-1234:
```
        self.settle_all(now);
        let digest = bearer_token_digest(token);
        self.workspaces
            .values()
            .find(|workspace| workspace.holds_live_bearer_digest(&digest, now))
            .map(|workspace| workspace.id.clone())
```

Test coverage that must stay green and unchanged (tests/all/workspace_grafana_api.rs): `only_a_live_bearer_credential_of_that_workspace_is_accepted` (:553), `a_credential_past_its_seconds_to_live_authenticates_nothing` (:700), `a_service_account_token_authenticates_and_records_its_use` (:761, asserting `serviceAccountTokens[0].lastUsedAt` moves from absent to a number at :815 and :838), `the_endpoint_answers_only_for_a_live_active_workspace` (:850), `a_credential_the_addressed_workspace_does_not_hold_reports_no_state` (:1237) and `a_live_credential_of_the_addressed_workspace_still_reads_its_state` (:1298); plus `a_minted_api_key_authenticates_at_the_endpoint_until_it_is_deleted` (:418).

## Steps to Reproduce

1. Open services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs and read `Workspace::holds_live_bearer_digest` (lines 905-915).
2. Read `Workspace::authorize_bearer_digest` immediately below it (lines 917-947): the same API-key walk (`now < key.expires && same_token_digest(..)`) and the same service-account walk (`!account.disabled`, `now < token.expires`, `same_token_digest(..)`) are written out a second time, with only `token.last_used = Some(now)` added.
3. Open src/service/workspace_api.rs and see that `serve` calls both on a single request — `holds_live_bearer_digest` at line 318 (before the non-ACTIVE 503 gate at 325) and `authorize_bearer_digest` at line 337 (after it).
4. Change one copy only — e.g. make the key expiry `now <= key.expires` in `holds_live_bearer_digest` — and observe that a request with a just-expired key now passes the first gate, is told the workspace's lifecycle status by the 503 branch, and is only then refused 401 by the second copy: the two copies disagree with nothing in the crate detecting it.
5. Confirm the single-homed form is already available: state.rs:1229-1234 (`workspace_holding_bearer_token`) answers the same question by calling `holds_live_bearer_digest` rather than restating it.
