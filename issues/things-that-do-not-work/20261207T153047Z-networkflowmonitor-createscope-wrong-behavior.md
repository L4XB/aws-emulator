Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975

# CreateScope stores duplicate targets, though the crate treats a scope's targets as a set keyed by identity

_Filed: 2026-12-07T15:30:47Z_
_Operation: CreateScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A scope's `targets` is handled everywhere else as a SET keyed by (region, targetType, accountId): `merged_targets` dedupes additions against what is present, `targets_already_present` refuses re-adding a held pair, and both sibling creates (`CreateMonitor`, `CreatePerformanceMonitor`) run their incoming list through `deduped_resources` so "a duplicated entry is stored once, and the record holds the same thing whether it was created that way or grown there" by the update. CreateScope alone stores the request's list verbatim, so a create naming one Region/account pair twice mints a record holding it twice — a state no UpdateScope can ever produce, and one no later call can repair (a delete removes both copies at once, and re-adding is refused as already present). GetScope then reports the duplicate pair back to the caller.

## Evidence

The set rule, src/state.rs:930-940:
```
/// A target's identity: the Region, the target type and the account it names —
/// the three members that say WHICH Region-account pair a target is, so a scope's
/// `targets` is edited as a set keyed by them, the way a monitor's resource lists
/// are keyed by [`identity`].
fn target_identity(target: &TargetResource) -> (String, String, String) {
```
and src/state.rs:974-978: "The `targets` list a scope ends with once an update's deletions and then its additions are applied: the target counterpart of [`merged_resources`], as a set keyed by [`target_identity`], so a replay of one update lands on the same targets and a target named twice is held once."

The create that breaks it, src/ops/create_scope.rs:240-257: the record is minted with `targets: input.targets,` (line 248) — no dedupe anywhere in `handle` (lines 177-272).

The siblings that keep it, src/ops/create_monitor.rs:258-265: "A monitor's resource lists are sets keyed by `type` + `identifier`, so a create stores the request's lists as sets too: a duplicated entry is stored once ..." `let local_resources = crate::state::deduped_resources(&input.local_resources);`, and src/ops/create_performance_monitor.rs:250-254 `let targets = crate::state::deduped_resources(&input.targets);`.

Test coverage: the sibling rule is pinned (tests/all/scope_monitor_lifecycle.rs:1629 case "a target named twice is stored once" for CreatePerformanceMonitor; tests/all/monitor_update.rs:304 "{member} is a set, so it holds no duplicate entry"). No test creates a SCOPE with a repeated target, so nothing pins the current behaviour.

## Steps to Reproduce

1. CreateScope(targets=[{region:<R>, targetIdentifier:{targetId:{accountId:'111111111111'}, targetType:'ACCOUNT'}}, {region:<R>, targetIdentifier:{targetId:{accountId:'111111111111'}, targetType:'ACCOUNT'}}]) — accepted 200.
2. GetScope(scopeId) — `targets` contains the same (region, account) pair twice; the equivalent CreatePerformanceMonitor/CreateMonitor request stores it once.
3. UpdateScope(scopeId, {"resourcesToAdd": [<that same pair>]}) — refused 400 "already in scope", so the duplicate can never be normalised; UpdateScope(scopeId, {"resourcesToDelete": [<that pair>]}) removes both copies at once.
