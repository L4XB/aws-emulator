Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: d0bec17f6098f209d262c3259eb95acde7ec134d

# SCEP enrolment authenticates a stored challenge password without re-checking that the connector is still serving

_Filed: 2026-12-10T09:07:08Z_
_Operation: GetChallengePassword | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d0bec17f6098f209d262c3259eb95acde7ec134d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The SCEP data plane's enrolment path (`PKIOperation`) reads the connector's status and matches the challenge password under TWO SEPARATE acquisitions of the store lock, with an `.await` on Amazon Web Services Private CA in between, and the second acquisition does not re-apply the status check.

`ScepDataPlane::serve` takes the lock, settles, requires `connector.is_active()`, copies the CA ARN out and DROPS the lock (`src/service/scep.rs:198-234`). It then awaits `enrolment::pki_operation`, which awaits `authority_certificate` (an in-process call into acm-pca, `src/service/scep/enrolment.rs:120-128`) before `enrol` -> `authenticated` re-locks the store (`src/service/scep/enrolment.rs:311-327`). `authenticated` resolves the record through `connector_addressed`, which filters only on the published access path and never on status (`src/state/addressing.rs:386-389`), and then matches the password with no `is_active` filter.

So a `DeleteConnector` that lands between the two lock acquisitions leaves the connector in `DELETING` for the whole `TRANSITION_SPAN` (500 ms, `src/state.rs:213`) with its challenge records still present, and an in-flight enrolment is then AUTHENTICATED and has a certificate issued from the CA — a success where the plane's own documented answer is a refusal. This is the one rule both control-plane readers of the same stored password apply under the lock they read it with; the enrolment path, which is the unauthenticated wire, is the only reader that skips it. The fix is the helper the crate already has: filter the record `authenticated` resolved with `StoredConnector::is_active`, exactly as `get_challenge_password.rs:177-179` does.

## Evidence

The rule the crate states for this plane, twice:
- `src/service/scep.rs:148-151`: "Owns the shared engine exactly as a generated operation does, so every answer is computed from the SAME per-service store the control plane's handlers write: a connector's plane serves only while that connector's own record says it is `ACTIVE`, and one `DeleteConnector` removed serves nothing."
- `src/service/scep/enrolment.rs:293-295`, on the very enum `authenticated` returns: "/// None of them is — including a connector that holds none at all, and one whose record\n/// says it is not serving.\n    Refused,"

The code under those comments does not implement the second half of that sentence:
- `src/service/scep/enrolment.rs:318-327`: `let Some(connector) = store.connector_addressed(addressed) else { return Authentication::Refused; }; let matched = connector.challenges.values().any(|challenge| { ... verify_slices_are_equal(challenge.password.as_bytes(), password.as_bytes()) ... });` — no status is consulted.
- `src/state/addressing.rs:386-389`: `self.connector(&addressed.region, &addressed.connector_arn()).filter(|connector| connector.is_published_at(&addressed.access_path))` — the resolver filters the ACCESS PATH only.

The status gate is in a different lock scope, released before the await:
- `src/service/scep.rs:222-234`: `let Some(connector) = store.connector_addressed(&addressed) else { ... }; connector.is_active().then(|| connector.certificate_authority_arn.clone())` then `};` closes the block (lock dropped) and `let Some(certificate_authority_arn) = serving else { return refused(NOT_SERVING_STATUS, "This SCEP connector is not active, so its endpoint does not serve yet."); };`
- `src/service/scep/enrolment.rs:120-121`: `let Some(authority_certificate) = authority_certificate(ctx, &addressed.region, certificate_authority_arn).await` — the await between the two lock acquisitions.

The sibling that applies the rule the enrolment skips, under the same lock it reads the password with:
- `src/ops/get_challenge_password.rs:177-183`: `let serving = store.owning_connector(&region, &input.challenge_arn).is_some_and(crate::state::StoredConnector::is_active); let stored = store.challenge(&region, &input.challenge_arn).filter(|_| serving).ok_or_else(|| not_found(&input.challenge_arn))?;` — with its handler doc at `:167-176` stating "it exists for a caller only while that connector is in the one status that lets it serve one. A connector in any other status — a teardown already accepted, a creation not yet landed — cannot authenticate a request with this password".
- `src/ops/create_challenge.rs:297-303` applies the same `is_active` precondition when minting one.

The window is non-zero by construction: `src/state.rs:213` `pub const TRANSITION_SPAN: Duration = Duration::from_millis(500);` and `StoredConnector::begin_deletion` (`src/state.rs:450-462`) only sets `status = DELETING` and schedules removal, so the challenge records (and their passwords) stay in the record for that span.

Test coverage: `tests/all/connector_scep_enrolment.rs` exercises the enrolment, and `tests/all/connector_endpoint_host_routing.rs:642` pins the 503 for a connector that is not active at plane entry; no test covers a delete that lands after the entry gate, so nothing pins the current behaviour.

## Steps to Reproduce

1. Create a connector (CreateConnector) and wait for `GetConnector` to report `Status` `ACTIVE`; create a challenge for it (CreateChallenge) and keep the `Password`.
2. Build a SCEP `PKCSReq` pkiMessage carrying that challenge password and POST it to `<Endpoint>?operation=PKIOperation`.
3. While that request is between the status gate (`src/service/scep.rs:226`) and the password match (`src/service/scep/enrolment.rs:321`) — i.e. during the awaited `authority_certificate` call — issue `DeleteConnector` for the same connector, which answers 202 and leaves the record in `DELETING` for 500 ms.
4. Expected per `src/service/scep.rs:148-151` and `src/service/scep/enrolment.rs:293-295`: the enrolment is refused (a connector whose record says it is not serving authenticates nothing).
5. Actual: `authenticated` resolves the `DELETING` record through `connector_addressed` (no status filter), matches the password and returns `Authenticated`, so the private CA issues the device's certificate and the plane answers 200 with a SUCCESS `CertRep`.
6. For comparison, `GetChallengePassword` on the same challenge during that same window answers 404 (`src/ops/get_challenge_password.rs:177-183`).
