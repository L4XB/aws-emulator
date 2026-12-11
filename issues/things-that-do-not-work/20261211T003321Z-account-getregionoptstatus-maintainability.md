Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 660abe97fa4e1217ce4bcb3589ace949f44b7048

# GetRegionOptStatus re-composes the "status this account reports for one Region" rule instead of calling the crate's reported_region_status, which ListRegions goes through

_Filed: 2026-12-11T00:33:21Z_
_Operation: GetRegionOptStatus | Class: maintainability_

> _Note: this issue was identified against the code base at commit `660abe97fa4e1217ce4bcb3589ace949f44b7048`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states the per-Region reported-status rule once, in `Account::reported_region_status`: resolve the Region's kind off the catalog (`None` for a code the catalog does not hold), read the account's opt state for that kind as of `now`, and render it on the wire. `ListRegions` decides through that helper (via `Account::reported_regions`), and its handler comment claims the two reads therefore "cannot disagree".

`GetRegionOptStatus`, the operation that reports exactly that one value, does not call the helper: it re-writes the same three steps inline (`state::region_kind(..)` -> `account.region_opt_state(.., kind, now)` -> `status.as_wire()`), using the `None` arm of `region_kind` as its unknown-Region refusal. That is the same LOGIC in two places, so the two copies can drift: a change to how a reported status is derived (for instance the `ENABLED_BY_DEFAULT`-is-the-only-status rule the helper's own doc states) lands in the helper and reaches `ListRegions`, while `GetRegionOptStatus` keeps its private re-composition and the "cannot disagree" claim stops holding.

The fix is a call: `account.reported_region_status(&input.region_name, now)`, with its `None` mapped to `state::unknown_region(..)` — the helper already returns `Option<&'static str>` precisely for a code the catalog does not hold, so every response byte and the refusal precedence stay exactly as they are today.

## Evidence

The one statement of the rule, and the `None` arm that is this operation's refusal condition — services/service-com-amazonaws-account-account/src/state.rs:1349-1364:

```
    /// The `RegionOptStatus` this account reports for `region_name` as of `now`:
    /// the status an opt-in call stored for it, settled, else its
    /// [`REGION_CATALOG`] status. `None` for a Region code the catalog does not
    /// hold.
    ///
    /// A Region AWS turns on by default is never opted out of, so a stored
    /// status is honoured only where the catalog admits one — which keeps
    /// `ENABLED_BY_DEFAULT` the one status such a Region can report.
    pub fn reported_region_status(
        &self,
        region_name: &str,
        now: SystemTime,
    ) -> Option<&'static str> {
        let kind = region_kind(region_name)?;
        Some(self.region_opt_state(region_name, kind, now).as_wire())
    }
```

the path that DOES call it — services/service-com-amazonaws-account-account/src/state.rs:1366-1376:

```
    /// Every Region in [`REGION_CATALOG`], in catalog order, with the status this
    /// account reports for it as of `now` — what `ListRegions` projects.
    pub fn reported_regions(&self, now: SystemTime) -> Vec<(&'static str, &'static str)> {
        REGION_CATALOG
            .iter()
            .filter_map(|(name, _)| {
                self.reported_region_status(name, now)
                    .map(|status| (*name, status))
            })
            .collect()
    }
```

and the claim `ListRegions` makes about the two reads — services/service-com-amazonaws-account-account/src/ops/list_regions.rs:277-282:

```
        let mut page: Vec<(&str, &str)> = account
            // As of `now`: a Region whose opt-in or opt-out has come due since
            // it was recorded reports its terminal status here too, so the list
            // and `GetRegionOptStatus` cannot disagree.
            .reported_regions(now)
```

The second copy of the same three steps — services/service-com-amazonaws-account-account/src/ops/get_region_opt_status.rs:191-205:

```
        let Some(kind) = crate::state::region_kind(&input.region_name) else {
            return Err(GetRegionOptStatusErrorModeled::ValidationException(
                crate::state::unknown_region(&input.region_name),
            )
            .into());
        };
        // The status as of now: a transition the CLOCK already owes reads as
        // its terminal status, whether or not anybody wrote it back.
        let status = account.region_opt_state(&input.region_name, kind, now);

        Ok(GetRegionOptStatusOutput {
            // "The Region code that was passed in."
            region_name: Some(input.region_name),
            region_opt_status: Some(status.as_wire().to_string()),
        })
```

Test coverage that must stay green and unchanged: `tests/all/region_opt_in.rs` (the enable/disable/read lifecycle and the settled statuses), `tests/all/region_opt_in_listing.rs` (the list projection over stored `RegionOptState`s, including `catalog_region_status`), `tests/all/region_opt_target_rule.rs` and `tests/all/region_opt_target_refusal_over_the_whole_catalog.rs` (the unknown-Region / not-an-opt-target refusals of `RegionName`), and `tests/all/account_target_composition_is_shared.rs` (which pins that the account-target 403 outranks this operation's own `RegionName` 400).

## Steps to Reproduce

1. Open services/service-com-amazonaws-account-account/src/state.rs:1349-1364 and read `Account::reported_region_status`: region_kind -> region_opt_state -> as_wire, with `None` for a code the catalog does not hold.
2. Open services/service-com-amazonaws-account-account/src/state.rs:1366-1376 and services/service-com-amazonaws-account-account/src/ops/list_regions.rs:277-282: `ListRegions` reaches that helper and claims the list and `GetRegionOptStatus` cannot disagree.
3. Open services/service-com-amazonaws-account-account/src/ops/get_region_opt_status.rs:191-205: the same three steps are written again inline, so the helper is bypassed by the very operation the comment names.
4. Replace the inline composition with `account.reported_region_status(&input.region_name, now)`, mapping `None` to `crate::state::unknown_region(&input.region_name)`; run the account crate's test suite — every response and every assertion above is unchanged.
