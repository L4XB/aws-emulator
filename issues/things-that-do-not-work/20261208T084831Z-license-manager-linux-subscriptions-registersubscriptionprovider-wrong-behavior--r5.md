Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 28531bbb11421dfa5beb09515f2505902337b13f

# A re-registration naming the same SecretArn computes a fresh token verdict and then discards it, so a rotated secret can never move the registration's status

_Filed: 2026-12-08T08:48:31Z_
_Operation: RegisterSubscriptionProvider | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `28531bbb11421dfa5beb09515f2505902337b13f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegisterSubscriptionProvider` re-reads the named secret and re-judges its access token on EVERY call (the handler's own stated reason is that the secret's VALUE can change under an unchanged ARN — deletion or rotation). The verdict that read produces is then handed to `state::register_provider`, which forwards it to `SubscriptionProviderRecord::point_at_secret` — and that function returns before writing anything whenever the stored `secret_arn` equals the one the call named. So for a secret rotated IN PLACE (same ARN, new `SecretString`) the freshly computed verdict is silently thrown away:

* a registration left `INVALID` by a token the validation rejected stays `INVALID` forever even after the same secret is rotated to a live offline token — the call answers HTTP 200 with `SubscriptionProviderStatus: INVALID`, `GetRegisteredSubscriptionProvider` keeps reporting `INVALID` plus the rejection message, and no later call can repair it (the only recovery path the crate has is naming a DIFFERENT `SecretArn`);
* conversely, a registration that is `ACTIVE` stays `ACTIVE` after the same secret is rotated to a token the validation would reject (`nbf` in the future, or an expiry inside `TOKEN_VALIDATION_DELAY`): the `Rejected` verdict this call computed is dropped, so the status keeps reporting on a token the service no longer holds.

The same single read is allowed to decide a REFUSAL (a rotation to an unreadable value or to something that is not a token at all is refused with `ValidationException`) but is not allowed to decide the STATUS, which is the inconsistency: the handler classifies "same SecretArn" as the `@idempotent` repeat — "the same credential" — while the same file documents that the credential behind that ARN can have changed.

## Evidence

Handler, stating why the credential is re-read on every call — `src/ops/register_subscription_provider.rs:39-42`:
```
//! The credential is checked on EVERY call, ahead of that path, because the check is about
//! the request's own credential rather than about what the store holds: a call made after
//! the secret was deleted or rotated to a value that is not an access token no longer names
//! a credential this service can use, and is refused like any other such call.
```
The same file, treating an unchanged ARN as "nothing changed" — `src/ops/register_subscription_provider.rs:34-37`:
```
//! registration holds becomes the one this call named. Naming the same secret again is the
//! `@idempotent` repeat and changes nothing; naming another one is how the stored
//! credential is replaced, which puts the registration back in `PENDING` while the new
//! token is validated.
```
The verdict IS computed on that path — `src/ops/register_subscription_provider.rs:216-237` (`resolve_credential(...).await` → `let verdict = match credential { CredentialLookup::Usable(verdict) => verdict, ... }`) and passed into the store — `src/ops/register_subscription_provider.rs:247-255`:
```
        let record = state
            .register_provider(
                &region,
                &input.subscription_provider_source,
                &input.secret_arn,
                input.tags.clone().unwrap_or_default(),
                verdict,
                now,
            )
```
Where it is dropped — `src/state.rs:555` calls `record.point_at_secret(secret_arn, verdict, now);`, and `src/state.rs:283-292`:
```
    fn point_at_secret(&mut self, secret_arn: &str, verdict: TokenVerdict, now: SystemTime) {
        if self.secret_arn == secret_arn {
            return;
        }
        self.secret_arn = secret_arn.to_string();
        self.status = PROVIDER_STATUS_PENDING.to_string();
        self.status_message = None;
        self.token_verdict = verdict;
        self.settles_at = Some(now + TOKEN_VALIDATION_DELAY);
    }
```
Test coverage: the crate's recovery test only ever re-points at a DIFFERENT secret — `tests/all/provider_token_window.rs:318-330` ("The same source, pointed at another secret: the stored credential is replaced, so the registration is validated again"), and the repeat rows (`tests/all/provider_status_transition.rs:178-194`, `tests/all/subscription_provider_registration.rs:503-516`) repeat the call with the secret's value UNCHANGED. No test rotates a secret's value under an unchanged ARN, so the discarded-verdict path is unpinned.

## Steps to Reproduce

1. Mount this service beside the Secrets Manager emulator; call secretsmanager CreateSecret with a SecretString holding a Red Hat offline token whose `nbf` is one hour in the future and `exp` one day out (the shape `tests/all/provider_token_window.rs:283-288` uses).
2. POST /subscription/RegisterSubscriptionProvider {"SubscriptionProviderSource":"RedHat","SecretArn":"<that secret's ARN>"} — 200, SubscriptionProviderStatus PENDING.
3. Wait past crate::state::TOKEN_VALIDATION_DELAY (500 ms) and POST /subscription/GetRegisteredSubscriptionProvider with the minted ARN — status INVALID with the token message, as expected.
4. Call secretsmanager PutSecretValue on the SAME secret ARN, now holding a live offline token (`exp` one day out, no `nbf`).
5. POST /subscription/RegisterSubscriptionProvider again with the SAME SubscriptionProviderSource and the SAME SecretArn — the handler reads the new value, judges it Honoured, and still answers SubscriptionProviderStatus INVALID.
6. Wait again and POST /subscription/GetRegisteredSubscriptionProvider / ListRegisteredSubscriptionProviders — the registration is still INVALID with the stale rejection message and never settles again, although the credential this service now holds for it is one it accepted.
7. Mirror case: register a live token, let it settle ACTIVE, PutSecretValue a token whose `nbf` is in the future, re-register with the same ARN — the registration stays ACTIVE and the Rejected verdict the call computed is dropped.
