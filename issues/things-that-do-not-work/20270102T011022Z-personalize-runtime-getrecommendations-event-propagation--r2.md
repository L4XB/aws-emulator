Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# The inference registry has no withdraw seam for a recommender, so a recommender registration can never leave it — campaigns and filters both have one

_Filed: 2027-01-02T01:10:22Z_
_Operation: GetRecommendations | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` is the inference registry for THREE resource kinds — campaign, recommender and filter — and the module states the rule for all three together: each exists only after its own seam registered it, and the read rule "is applied to every ARN member through the ONE resolver all three kinds share … so a kind cannot drift from it".

Two of the three kinds also carry the OTHER half of that seam: `deregister_campaign` and `deregister_filter`, each documented as existing so that "no later request is served from a deployment the control plane no longer holds" / "no later recommendation is filtered by an expression the control plane no longer holds". The recommender kind has no such function at all — `guard.recommenders` is only ever inserted into, never removed from — so once `register_recommender` has taken an ARN, nothing in this crate can ever take it back out.

The consequence for `GetRecommendations`, the one operation that resolves `recommenderArn` (`resolve()` -> `state.recommender(arn, …)`): a recommender the control plane has deleted stays ACTIVE in the inference registry forever and keeps answering 200 with the catalog it was registered with, because `resolve` can only ever find the entry no one removed. The same registry answers a DELETED campaign and a DELETED filter correctly (`Denied::unresolvable`), through the withdraw half this kind is missing.

The same asymmetry also closes the door on the read/write symmetry the rest of the module keeps: all three kinds have a register seam, all three have a read seam (`campaign`, `recommender`, `stored_filter`), and exactly one of the three is missing its withdraw seam. Note this is latent rather than live today only because the sibling control plane's `DeleteRecommender` is itself still a 501 scaffold, so no caller can even ask — the registry side of the gap is in this crate and is what a reviewer can see from the quoted text.

## Evidence

The rule stated for all three kinds together — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:51-71`:
```
//! A campaign, a recommender and a filter come into being through the Amazon
//! Personalize CONTROL PLANE (`CreateCampaign`, `CreateRecommender`, `CreateFilter`)
//! — operations this runtime service does not serve. So this emulator registers them
//! through three seams, [`register_campaign`], [`register_recommender`] and
//! [`register_filter`] …
//! * A campaign, recommender or filter exists **only** after its seam registered it,
//!   … That rule, with the reference check in
//!   front of it, is applied to every ARN member through the ONE resolver all three kinds
//!   share ([`resolution`], [`resolve`](…)), so
//!   a kind cannot drift from it.
```

The withdraw half the CAMPAIGN kind has — `src/state.rs:1431-1446`:
```
/// Withdraw the campaign registered under `arn` — the other half of
/// [`register_campaign`], for the control plane that deletes a deployment.
///
/// … The entry is REMOVED rather than marked, so every
/// inference operation then refuses the ARN exactly as one that was never registered
/// ([`Denied::unresolvable`]) and no later request is served from a deployment the
/// control plane no longer holds.
pub fn deregister_campaign<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> bool {
    …
    guard.campaigns.remove(arn).is_some()
}
```

The withdraw half the FILTER kind has — `src/state.rs:1537-1552`:
```
/// Withdraw the filter registered under `arn` — the other half of [`register_filter`],
/// for the control plane that deletes a filter.
///
/// … The entry is REMOVED rather than marked, so an inference request naming
/// it is refused exactly as one naming a filter that was never registered
/// ([`Denied::unresolvable`]) and no later recommendation is filtered by an expression the
/// control plane no longer holds.
pub fn deregister_filter<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> bool {
    …
    guard.filters.remove(arn).is_some()
}
```

The RECOMMENDER kind has only the register half — `src/state.rs:1448-1476`:
```
/// Register a domain recommender.
…
pub fn register_recommender<Eng: Send + Sync + 'static>(
    engine: &Eng,
    recommender: Recommender,
) -> bool {
```
and no removal exists anywhere in the crate: `grep -n 'deregister' src/` -> only `src/state.rs:1440: pub fn deregister_campaign` and `src/state.rs:1546: pub fn deregister_filter`; `grep -n 'recommenders\.remove' src/` -> no matches (the map is only ever written at `src/state.rs:1472-1474`: `guard.recommenders.insert(recommender.arn.clone(), recommender);`).

The operation that reads the kind — `src/ops/get_recommendations.rs:580-592`:
```
        (None, Some(arn)) => {
            let recommender = state
                .recommender(arn, INVALID_ARN_WORDING, now)
                .map_err(deny)?;
```
and the resolver it goes through, which can only refuse an ARN the registry does not hold — `src/state/resolution.rs:125-129`:
```
        require_reference(arn, R::KIND, wording)?;
        R::registry(self)
            .get(arn)
            .filter(|record| record.is_active(now))
            .ok_or_else(|| Denied::unresolvable(arn))
```

The callers that prove the seams are the control plane's delete path, and that the recommender kind has no counterpart to call: `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs:206` `runtime::deregister_campaign(&*self.engine, &input.campaign_arn);`, `…/src/ops/delete_filter.rs:187` `runtime::deregister_filter(&*self.engine, &input.filter_arn);`, `…/src/ops/create_recommender.rs:346` `if !runtime::register_recommender(&*self.engine, recommender) {`.

Test coverage: `tests/all/pending_resource_activation.rs:151-159` and `tests/all/unresolved_resource_arns.rs:91` register recommenders and pin that an unregistered/not-yet-active recommender is refused; no test registers a recommender and then withdraws it, because there is no function to call.

## Steps to Reproduce

1. Read `src/state.rs:51-71`: campaign, recommender and filter are ONE rule, applied through one resolver, so "a kind cannot drift from it".
2. Read `src/state.rs:1431-1446` and `src/state.rs:1537-1552`: the campaign and filter kinds each carry a withdraw seam whose documented purpose is that "no later request is served from a deployment the control plane no longer holds".
3. `grep -n 'deregister\|recommenders\.remove' services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/` — only `deregister_campaign` and `deregister_filter` exist; the `recommenders` map is never removed from.
4. Register a recommender through `registry::register_recommender` and call POST /recommendations with its `recommenderArn`: it is served from `src/ops/get_recommendations.rs:580-592`.
5. Observe there is no call an emulator-internal caller (the control plane's `DeleteRecommender`) could make to take that registration back out, where the same caller withdraws a campaign (`delete_campaign.rs:206`) and a filter (`delete_filter.rs:187`) — so the recommender entry, and the 200 it produces, outlive any deletion.
