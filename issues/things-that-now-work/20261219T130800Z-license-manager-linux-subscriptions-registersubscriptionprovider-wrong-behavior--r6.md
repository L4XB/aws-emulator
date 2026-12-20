Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: f04cc156721458f624a6ae46822ba3a22e0f7aa1

# A registration placed in a terminal INVALID status carries the Honoured token verdict, which point_at_credential does read

_Filed: 2026-12-19T13:08:00Z_
_Operation: RegisterSubscriptionProvider | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f04cc156721458f624a6ae46822ba3a22e0f7aa1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SubscriptionProviderRecord::settled` is the constructor for "a registration already in a terminal `status` ... for a record this service's state holds without a registration call having produced it". It hard-codes `token_verdict: TokenVerdict::Honoured` for EVERY terminal status it is handed — `PROVIDER_STATUS_INVALID` included — and justifies that with the comment "Terminal already: no validation is owed this record, so the verdict is never read."

That claim is false inside this same crate. `SubscriptionProviderRecord::point_at_credential` — the function `RegisterSubscriptionProvider` re-points an existing registration's credential through (`register_provider` -> `record.point_at_credential(secret_arn, verdict, now)`) — READS `self.token_verdict` to decide whether the credential changed:

    if same_secret && self.token_verdict == verdict { return; }

So a registration stored through `settled(.., PROVIDER_STATUS_INVALID, ..)` carries a verdict (`Honoured`) that contradicts its own status (`INVALID`), and a later `RegisterSubscriptionProvider` naming that same `SecretArn` whose token this service judges honoured is read as the `@idempotent` repeat: `point_at_credential` returns early, `settles_at` stays `None`, and the registration keeps reporting `INVALID` with no validation ever scheduled — a state no amount of re-registering the honoured credential can leave. The only reason the production code does not hit this today is that every production record is built by `registered()`/`settle()`, where `status` and `token_verdict` always agree; nothing in `settled`'s signature or in the type enforces that, and the comment under it tells the next reader the field does not matter.

The defect is the contradiction between the stated rule and the code that reads the field: either `settled` must derive the verdict from the terminal `status` it was given (`Rejected` for `INVALID`, as `settle` itself pairs them), or the comment claiming the verdict is never read has to go — it is the only thing that makes the hard-coded `Honoured` look safe.

## Evidence

The rule, stated in a comment — `src/state.rs:232-235` (inside `SubscriptionProviderRecord::settled`, declared at `src/state.rs:215-222` with doc "A registration already in a terminal `status` as of `now`, for a record this service's state holds without a registration call having produced it", `src/state.rs:208-209`):
```
            settles_at: None,
            // Terminal already: no validation is owed this record, so the verdict is never
            // read.
            token_verdict: TokenVerdict::Honoured,
```

The code that breaks it — `src/state.rs:316-332` (`SubscriptionProviderRecord::point_at_credential`):
```
        let same_secret = self.secret_arn == secret_arn;
        let verdict = match verdict {
            Some(verdict) => verdict,
            // Nothing established about the value behind the secret already held: no
            // evidence to move this registration's status on, in either direction.
            None if same_secret => return,
            None => TokenVerdict::Honoured,
        };
        if same_secret && self.token_verdict == verdict {
            return;
        }
```

The path that reaches it from the operation — `src/state.rs:588-600` (`register_provider`), called from `src/ops/register_subscription_provider.rs:253-261`:
```
        if let Some(arn) = self.registered_arn(source) {
            let record = self
                .providers
                .get_mut(&arn)
                .expect("the ARN was just read out of the same map");
            ...
            merge_tags(&mut record.tags, tags)?;
            record.point_at_credential(secret_arn, verdict, now);
            return Ok(record.clone());
        }
```

And `settle` itself, which is the pairing `settled` contradicts — `src/state.rs:264-277`:
```
        match &self.token_verdict {
            TokenVerdict::Honoured => {
                self.status = PROVIDER_STATUS_ACTIVE.to_string();
            ...
            TokenVerdict::Rejected(status_message) => {
                self.status = PROVIDER_STATUS_INVALID.to_string();
```

A caller that places an `INVALID` record through this constructor already exists — `tests/all/shared_provider_projection.rs:168-175`:
```
    let mut record = SubscriptionProviderRecord::settled(
        arn.clone(),
        RED_HAT.to_string(),
        row.secret_arn.clone(),
        row.status.to_string(),
        HashMap::new(),
        SystemTime::now(),
    );
```
(`row.status` spans the terminal statuses that suite projects, `PROVIDER_STATUS_INVALID` among them.)

Test coverage of the behaviour that must stay unchanged: `tests/all/provider_credential_rotation.rs` and `tests/all/provider_status_transition.rs` (the `registered`/`settle`/`point_at_credential` production path), `tests/all/shared_provider_projection.rs` (the `settled`-placed records' projection), `tests/all/subscription_provider_registration.rs`.

## Steps to Reproduce

1. Read `src/state.rs:232-235`: `SubscriptionProviderRecord::settled` sets `token_verdict: TokenVerdict::Honoured` for any terminal `status` it is given, with the comment "no validation is owed this record, so the verdict is never read".
2. Read `src/state.rs:324-326`: `point_at_credential` reads exactly that field — `if same_secret && self.token_verdict == verdict { return; }` — so the verdict IS read for any record a `RegisterSubscriptionProvider` call re-points.
3. Place a registration with `SubscriptionProviderRecord::settled(arn, "RedHat", secret, PROVIDER_STATUS_INVALID, tags, now)` (as `tests/all/shared_provider_projection.rs:168-175` does) and insert it into `state.providers`.
4. Call `RegisterSubscriptionProvider` with `SubscriptionProviderSource: RedHat` and the SAME `SecretArn`, the secret holding a Red Hat offline token this service judges honoured.
5. Observe `register_provider` -> `point_at_credential`: `same_secret` is true and the stored `token_verdict` (`Honoured`) equals the fresh verdict, so the call returns early — `status` stays `INVALID`, `settles_at` stays `None` and `status_message` stays as placed. `GetRegisteredSubscriptionProvider` keeps reporting `INVALID` for a credential the service accepted, and no repeat of the call can move it.
