Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 7c99ad42bc2186c48a15a1ced9ea8195550bacc5

# A ListNotificationRules NextToken minted at one regional endpoint is resumed at another, answering a truncated/empty page while that region holds rules

_Filed: 2026-12-08T04:06:58Z_
_Operation: ListNotificationRules | Class: pagination_

> _Note: this issue was identified against the code base at commit `7c99ad42bc2186c48a15a1ced9ea8195550bacc5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The page-token codec in `crate::state` scopes a token by two things only: a `v1:` version prefix and the LISTING that minted it. `ListNotificationRules` is the one listing of this crate whose total order is REGION-scoped (`rules_in_region_order(region)`), yet the token it mints carries no region and `page_start` accepts a token minted by any regional endpoint of the same listing.

Consequence: a token minted by the us-east-1 endpoint decodes at the eu-west-1 endpoint and is applied as `rule.sequence >= start` against eu-west-1's own order. Because `sequence` comes from one account-wide counter (`take_sequence`), rules created earlier in another region all sit below the resumed position, so the endpoint answers HTTP 200 with `NotificationRules: []` (or a truncated page) and no `NextToken` while it really holds rules — instead of the `InvalidNextTokenException` the crate states a token "this listing did not mint" earns.

This is the REGION dimension of token scoping, not the cross-listing dimension: the already-fixed cross-listing gap was closed by putting the listing NAME in the token (`encode_page_token(listing, next_position)`), which does nothing about the region. The crate already applies region scoping to its OTHER opaque caller token (the idempotency ledger key is `(region, operation, token)`), for the stated reason that a rule is held by the region whose endpoint minted it — the page token skips that same scoping. `ListTargets` (deliberately account-wide) and `ListEventTypes` (static catalog) are unaffected, so the gap is specific to this listing.

## Evidence

The order this listing pages over is per-REGION — `src/state.rs:502-505`:
```
/// Every rule THIS REGION holds, in the stable creation order page tokens resume in. A
/// listing is served by a regional endpoint, so it names only that region's rules.
pub fn rules_in_region_order(&self, region: &str) -> Vec<&NotificationRule> {
```

The token carries only version + listing — `src/state.rs:936-944`:
```
/// Hex keeps the token inside `NextToken`'s `^[\w/+=]+$` pattern, the version prefix is
/// what makes a token from anywhere else fail to decode, and the listing name is what
/// makes a token one listing minted fail to decode for another: the position a token
/// carries only means anything in the total order its own listing pages over.
pub fn encode_page_token(listing: &str, next_position: u64) -> String {
    hex::encode(format!("v1:{listing}:{next_position}"))
```
and the only scope check on decode is the listing name — `src/state.rs:954-957`: `if minted_by != listing { return None; }`.

The handler resolves a region for the ORDER but not for the TOKEN — `src/ops/list_notification_rules.rs:138`: `let region = st::request_region(ctx.parts());`; `src/ops/list_notification_rules.rs:161`: `let start = st::page_start(Self::NAME, input.next_token.as_deref()).map_err(...)`; `src/ops/list_notification_rules.rs:180-183`:
```
let matching: Vec<(u64, NotificationRuleSummary)> = store
    .rules_in_region_order(&region)
    .into_iter()
    .filter(|rule| rule.sequence >= start)
```

The sibling scoping this crate applies to its other opaque token — `src/state.rs:1082-1092` + `:1093-1097`:
```
/// The ledger key for an idempotency token: the REGION the request was signed for and
/// the OPERATION as well as the token, so one token used on two operations cannot hand
/// either of them the other's resource, and a token first used at one regional endpoint
/// has no memory at another.
...
/// a notification rule is held by the region whose endpoint minted it, so a ledger
/// shared across regions would answer a replay with a resource the endpoint that served
/// the replay does not hold
fn idempotency_key(region: &str, operation: &str, token: &str) -> String {
    fingerprint_parts([region, operation, token])
```

The rule the crate's own test states, which this breaks — `tests/all/event_type_catalog_and_next_token.rs:443-447`:
```
/// RULE: a `NextToken` is opaque state of the listing that minted it — the position it
/// marks is a place in that listing's own total order — so only that listing resumes it
/// and every other paginated operation refuses it as a token it cannot decode (HTTP 400
/// `InvalidNextTokenException`), rather than reading it as a position in an order it never
/// paged over.
```
and `tests/all/event_type_catalog_and_next_token.rs:517-519`: "a listing handed another one's token refuses it — it never resumes at that position and so never answers a truncated or empty page while its own order still holds entries."

Test coverage: `a_token_is_resumed_only_by_the_listing_that_minted_it` (`tests/all/event_type_catalog_and_next_token.rs:452-515`) crosses every ORDERED PAIR of listings but sends every call through `emulator.post(...)` (one region); `tests/all/rule_id_correlation.rs:179-212` follows `NextToken` "to the end at" one region only. No test pins the cross-region case either way.

## Steps to Reproduce

1. POST /createNotificationRule twice signed for eu-west-1 (distinct Names and distinct Target addresses), so those two rules take the first account-wide sequences (0 and 2).
2. POST /createNotificationRule twice signed for us-east-1 (distinct Names/addresses), so those rules take later sequences (4 and 6).
3. POST /listNotificationRules signed for us-east-1 with {"MaxResults": 1}: the page holds the rule at sequence 4 and carries a NextToken that encodes position 5 (hex of "v1:ListNotificationRules:5").
4. POST /listNotificationRules signed for eu-west-1 with {"NextToken": "<the token from step 3>"}: the token decodes (only the listing name is checked), start = 5, and both eu-west-1 rules have sequence < 5 — the answer is HTTP 200 with "NotificationRules": [] and no NextToken, although that endpoint holds two rules.
5. Repeat step 4 without the token to confirm the same endpoint lists both rules, showing the token silently emptied the listing instead of earning the modelled InvalidNextTokenException.
