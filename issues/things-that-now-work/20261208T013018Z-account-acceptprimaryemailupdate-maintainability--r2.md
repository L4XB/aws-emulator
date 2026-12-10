Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: c3943940a512ea8b5472bad9640812f6a3f6ec1b

# AcceptPrimaryEmailUpdate runs the account-target composition and then its second half again, instead of the two halves in order its sibling uses

_Filed: 2026-12-08T01:30:18Z_
_Operation: AcceptPrimaryEmailUpdate | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c3943940a512ea8b5472bad9640812f6a3f6ec1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The state module states the account-target rule once, as two halves (`target_account_id`, then `accessible_account_mut` / `creatable_account_mut`) plus three named COMPOSITIONS of them, and it states explicitly what a handler that has to read the store BETWEEN the halves must do: call the two halves in that order. `StartPrimaryEmailUpdate`, `PutContactInformation`, `EnableRegion` and `DisableRegion` all do exactly that.

`AcceptPrimaryEmailUpdate` is in the same situation — it must ask the store-wide question `primary_email_in_use_by_other` after the target is resolved and before the target record is borrowed mutably — but it does it differently: it calls the WHOLE no-create composition `target_account_mut(..)`, throws the borrowed record away keeping only `account_id`, and then calls the composition's second half `accessible_account_mut(&account_id)` a second time, mapping the same `AccessDeniedException` into the same error variant at both sites.

So the one rule "an AccountId the store holds no record of is this operation's authorization refusal" is decided and mapped twice inside this single handler, and the handler's own comment admits the second decision is vacuous ("so this borrow adds no refusal of its own"). The two copies can drift: either `map_err` site could later be reworded or re-ordered independently, and the handler no longer matches the one in-order shape every sibling with the same need uses. Stating it the sibling way — `crate::state::target_account_id(Some(&input.account_id))` first, then the single `accessible_account_mut(&account_id)` after the store-wide read — leaves every response byte-identical (both refusals are already produced by the same two shared helpers, `cannot_target_own_account` and `account_not_accessible`, in the same order) and leaves every existing test unchanged.

## Evidence

The rule this handler departs from — services/service-com-amazonaws-account-account/src/state.rs:1617-1622 (doc of `target_account_or_create`):

```
    /// A handler that must decide a refusal of its OWN about another input
    /// member in between — after the account target, which is decided whole and
    /// first, and before any record is created, so a refused call writes
    /// nothing — calls the two halves in that order instead, exactly as the
    /// no-create handlers that read the store between them do. Both paths
    /// decide the same rule with the same two refusals.
```

Copy 1 — services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs:203-209 (the WHOLE composition, record discarded):

```
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();
        let account_id = store
            .target_account_mut(Some(&input.account_id))
            .map_err(AcceptPrimaryEmailUpdateErrorModeled::AccessDeniedException)?
            .account_id
            .clone();
```

Copy 2 — the same composition's second half and the same mapping, 34 lines later, services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs:243-245:

```
        let account = store
            .accessible_account_mut(&account_id)
            .map_err(AcceptPrimaryEmailUpdateErrorModeled::AccessDeniedException)?;
```

The handler itself records that the second decision cannot refuse anything — accept_primary_email_update.rs:240-242:

```
        // was decided there, in one call, and the lock has not been released
        // since, so this borrow adds no refusal of its own.
```

The shape the crate's sibling with the identical need uses — services/service-com-amazonaws-account-account/src/ops/start_primary_email_update.rs:201-208 then :251-253 (halves in order, each called once):

```
        let account_id = match crate::state::target_account_id(Some(&input.account_id)) {
            Ok(account_id) => account_id,
            Err(denied) => {
                return Err(
                    StartPrimaryEmailUpdateErrorModeled::AccessDeniedException(denied).into(),
                )
            }
        };
...
        let account = store
            .creatable_account_mut(&account_id, now)
            .map_err(StartPrimaryEmailUpdateErrorModeled::AccessDeniedException)?;
```

and its own comment naming that choice, start_primary_email_update.rs:195-200: "The store-wide address question below stands between the two halves of the account-target composition, so the halves are called in order ... rather than as `target_account_or_create`".

The two halves exist as named methods — state.rs:1545-1551 (`accessible_account_mut`) and state.rs:1654-1660 (`target_account_id`) — so neither copy is needed to reach them.

Tests that already pin both refusals of this operation (responses must stay unchanged): tests/all/unknown_account_refusal.rs:177 (`/acceptPrimaryEmailUpdate` for an account the store holds no record of), tests/all/own_account_target_refusal.rs:298 and :508 (the caller's own account), tests/all/account_target_composition_is_shared.rs:199 and :398-422, tests/all/account_target_resolution_is_shared.rs:146 and :291, plus the acceptance suites tests/all/primary_email_update_acceptance.rs:198 and tests/all/primary_email_update_address_in_use.rs:201.

## Steps to Reproduce

1. grep -n "AccessDeniedException)?" services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs — two sites in one handler (lines 207 and 245), both mapping the account-target refusal.
2. grep -n "target_account_id\|accessible_account_mut\|creatable_account_mut" services/service-com-amazonaws-account-account/src/ops — every other handler that reads the store between the halves (start_primary_email_update, put_contact_information, enable_region, disable_region) calls `target_account_id` once and the second half once; accept_primary_email_update calls the whole composition plus the second half.
3. Read services/service-com-amazonaws-account-account/src/state.rs:1617-1622: the in-order-halves form is the shape the module states for precisely this case.
4. Replace the two sites with `crate::state::target_account_id(Some(&input.account_id))` before the lock and the single `store.accessible_account_mut(&account_id)` after `primary_email_in_use_by_other`, then run `cargo test -p service-com-amazonaws-account-account` (unknown_account_refusal, own_account_target_refusal, account_target_composition_is_shared, account_target_resolution_is_shared, primary_email_update_acceptance, primary_email_update_address_in_use) — every response and assertion is unchanged.
