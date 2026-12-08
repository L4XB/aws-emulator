Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: b7832fce450f77d5dfccf53054e249ec3feea9ec

# Subscribe and UpdateNotificationRule reach into state.rules with an un-region-scoped get_mut instead of rule_in_region_mut, duplicating the lookup and (in Subscribe) the not-found error

_Filed: 2026-12-08T13:27:13Z_
_Operation: Subscribe | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b7832fce450f77d5dfccf53054e249ec3feea9ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` offers three rule accessors and documents exactly what each is for: `rule_in_region` (read, region-scoped), `rule_in_region_mut` ("The same lookup for a handler that MUTATES the rule it found, so a write path resolves the ARN and the region once rather than looking the rule up twice"), and `rule_mut` ("for the one write that is NOT scoped to a region: dropping an address's associations with every notification rule of the account (`DeleteTarget`'s `ForceUnsubscribeAll`)").

Three write paths follow that: `Unsubscribe`, `TagResource` and `UntagResource` resolve the rule once through `rule_in_region_mut`, and `DeleteTarget` — the one account-wide write — uses `rule_mut`. Two write paths do not: `Subscribe` and `UpdateNotificationRule` first resolve the rule region-scoped and then mutate it through a SECOND, raw `store.rules.get_mut(&arn)` on the public map, bypassing both accessors.

Two consequences, both inside this crate:

1. The region predicate is implemented twice per request in these two handlers, and the mutating half of it is implemented nowhere — the `get_mut` write is correct only because an earlier line happened to filter `rule.region == region` for the same ARN under the same lock. Nothing at the write site expresses that, which is precisely the drift the `rule_in_region_mut` doc says it exists to prevent, and it contradicts that `rule_mut`'s doc calls `DeleteTarget` "the one write that is NOT scoped to a region" while two other handlers perform un-region-scoped mutable lookups.

2. In `Subscribe` the same `ResourceNotFoundException` over `st::no_rule_with_identifier(&arn)` is constructed twice, ten lines apart, and the second copy is unreachable (the first lookup already proved the key is present). Two copies of one error can drift; one of them is never executed, so a test could never catch the drift.

No response and no existing test changes if the two handlers resolve the rule once through the accessor the crate already provides (and the dead second not-found branch in `Subscribe` goes with it), because the region predicate and the error text are identical to what runs today.

## Evidence

The accessors and their stated purpose — `src/state.rs:328-349`:
```rust
    /// The rule `arn` names, if this REGION holds it. A rule is addressed through a
    /// regional endpoint, so an ARN from another region is not found here.
    pub fn rule_in_region(&self, region: &str, arn: &str) -> Option<&NotificationRule> {
        self.rules.get(arn).filter(|rule| rule.region == region)
    }

    /// The same lookup for a handler that MUTATES the rule it found, so a write path
    /// resolves the ARN and the region once rather than looking the rule up twice.
    pub fn rule_in_region_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut NotificationRule> {
        self.rules.get_mut(arn).filter(|rule| rule.region == region)
    }

    /// The rule `arn` names wherever the account holds it, for the one write that is NOT
    /// scoped to a region: dropping an address's associations with every notification rule
    /// of the account (`DeleteTarget`'s `ForceUnsubscribeAll`).
    pub fn rule_mut(&mut self, arn: &str) -> Option<&mut NotificationRule> {
        self.rules.get_mut(arn)
    }
```

The two paths that look the rule up twice and then write through the raw map —
`src/ops/subscribe.rs:225-243`:
```rust
        let arn = input.arn.clone();
        if store.rule_in_region(&region, &arn).is_none() {
            // This operation names the missing rule by the whole ARN it was given.
            return Err(SubscribeErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(st::no_rule_with_identifier(&arn)),
                },
            )
            .into());
        }
        {
            let Some(rule) = store.rules.get_mut(&arn) else {
                return Err(SubscribeErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(st::no_rule_with_identifier(&arn)),
                    },
                )
                .into());
            };
```
(the second `ResourceNotFoundException` is the same error built a second time, and is unreachable once the first lookup succeeded)

`src/ops/update_notification_rule.rs:219` then `:259`:
```rust
        let Some(current) = store.rule_in_region(&region, &input.arn).cloned() else {
```
```rust
            let Some(rule) = store.rules.get_mut(&arn) else {
```

The three sibling write paths that resolve it once, through the accessor:
- `src/ops/unsubscribe.rs:174`: `let Some(rule) = store.rule_in_region_mut(&region, &arn) else {`
- `src/ops/tag_resource.rs:217`: `let Some(rule) = store.rule_in_region_mut(&region, &input.arn) else {`
- `src/ops/untag_resource.rs:228`: `let Some(rule) = store.rule_in_region_mut(&region, &input.arn) else {`

And the one account-wide write the `rule_mut` doc names — `src/ops/delete_target.rs:173`: `if let Some(rule) = store.rule_mut(arn) {`.

Test coverage that pins the behaviour a fix must leave unchanged: `tests/all/rule_arn_authorization.rs:198-227` (a well-formed rule ARN naming no rule gets each operation's own absence answer, `Subscribe` among the rows), `tests/all/rule_id_correlation.rs:321-339` (`/subscribe` resolving a rule through an ARN rebuilt from a listing's `Id`), `tests/all/list_tags_for_resource.rs:445` ("RULE: a rule is addressed through the endpoint of the region that holds it"), and the subscribe/update rows of `tests/all/notification_rule_lifecycle.rs:4071` ("a call that leaves a notification rule holding something different MODIFIED the" rule).

## Steps to Reproduce

1. Read `src/state.rs:334-335`: `rule_in_region_mut` is documented as existing so "a write path resolves the ARN and the region once rather than looking the rule up twice".
2. Read `src/state.rs:344-346`: `rule_mut` is documented as serving "the one write that is NOT scoped to a region" — `DeleteTarget`'s `ForceUnsubscribeAll`.
3. Run `grep -rn 'rules.get_mut\|rule_in_region_mut\|rule_mut(' src/`: `unsubscribe.rs:174`, `tag_resource.rs:217` and `untag_resource.rs:228` call `rule_in_region_mut`; `delete_target.rs:173` calls `rule_mut`; `subscribe.rs:236` and `update_notification_rule.rs:259` call `store.rules.get_mut(&arn)` directly, after a separate region-scoped lookup at `subscribe.rs:226` / `update_notification_rule.rs:219`.
4. Read `src/ops/subscribe.rs:228-243`: the same `ResourceNotFoundException` with `st::no_rule_with_identifier(&arn)` is constructed in both branches; the second can only be reached if the key vanished between two statements holding the same store lock, i.e. never.
