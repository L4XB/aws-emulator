Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 418e4d124ab80d3c49711b4f6ee7dabe70117d09

# The cursor-payload census names three kinds of page key while four listings mint cursors — the searches listing's SearchIdentifier is absent

_Filed: 2026-12-29T05:10:30Z_
_Operation: ListPartnerAvailabilitySearches | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `418e4d124ab80d3c49711b4f6ee7dabe70117d09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate authenticates every page cursor through one payload layout (`cursor_payload` = scope digest + `CURSOR_FIELD_SEPARATOR` + the key the page ran to) and states the safety argument for that layout on `CURSOR_FIELD_SEPARATOR`'s own doc: the separator cannot be confused with a key because of WHICH keys the service's listings run to. That argument is stated over an enumeration of three key kinds, and the enumeration is stale.

`state::PAGINATED_LISTINGS` is the crate's own census of the paginated listings and now carries FOUR entries, the fourth being `ListPartnerAvailabilitySearches`. The key that listing's pages run to is a `SearchIdentifier` (`store.searches_in(..)` is keyed by it, and the handler hands `(id.clone(), summary)` pairs to `paginate`). `CURSOR_FIELD_SEPARATOR`'s doc enumerates only "a `ConnectionId`, an `environmentId` of this service's own catalog or an attach-point identifier".

No response changes today: a `SearchIdentifier` is the hyphenated-UUID text `^[0-9a-fA-F]{8}-...$` spells, so it carries no unit separator and the guarantee does hold for it. The defect is that the crate's own statement of WHY the payload layout is unambiguous covers three of the four sequences that use it, so a future change to `encode_cursor`/`decode_cursor`/`cursor_payload` can be reviewed against a census that silently omits the one listing a reviewer would not think to re-check — exactly the residue the earlier `PAGINATED_LISTINGS` census fix (which did grow to four) left behind at this second site.

## Evidence

The census of the listings, FOUR entries — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2591-2600`:
```rust
pub const PAGINATED_LISTINGS: [(&str, &str, &str); 4] = [
    ("ListConnections", "connections", CONNECTION_CURSOR_TAG),
    ("ListEnvironments", "environments", ENVIRONMENT_CURSOR_TAG),
    ("ListAttachPoints", "attachPoints", ATTACH_POINT_CURSOR_TAG),
    (
        "ListPartnerAvailabilitySearches",
        "items",
        partner_availability::SEARCH_CURSOR_TAG,
    ),
];
```

The stale census of the keys those listings run to, THREE kinds — `src/state.rs:2606-2610` (doc of `CURSOR_FIELD_SEPARATOR`, `src/state.rs:2611`):
```rust
/// The key a page ran to is a `ConnectionId`, an `environmentId` of this service's own
/// catalog or an attach-point identifier, all written in identifier characters, so one
/// carrying a unit separator is refused rather than split ([`decode_cursor`]); the digest
/// ahead of it is one fixed width of hexadecimal characters, so the payload names exactly
/// one scope and one key whatever a caller sends.
const CURSOR_FIELD_SEPARATOR: char = '\u{1f}';
```

The omitted fourth key kind — `src/ops/list_partner_availability_searches.rs:179-189` and `:207-213`:
```rust
            let summaries: Vec<(String, PartnerAvailabilitySearchSummary)> = store
                .searches_in(&region)
                .map(|(id, stored)| {
                    (
                        id.clone(),
                        crate::state::partner_availability::search_summary(id, stored, now),
                    )
                })
                .collect();
```
```rust
        let (items, next_token) = crate::state::paginate(
            summaries,
            cursor.as_deref(),
            input.max_results,
            &token_key,
            &scope,
        );
```
...where the map those ids key is `searches`, "keyed by `SearchIdentifier`" — `src/state.rs:406-412`:
```rust
    /// The partner availability searches, keyed by `SearchIdentifier`, each record
    /// carrying the Region it belongs to
```

The payload the census is the argument for — `src/state.rs:2755-2757`:
```rust
fn cursor_payload(scope: &str, last_key: &str) -> String {
    format!("{}{CURSOR_FIELD_SEPARATOR}{last_key}", scope_digest(scope))
}
```

Test coverage that pins the behaviour (and must stay unchanged): `tests/all/page_cursor_verdict_is_shared.rs`, `tests/all/page_cursors_are_only_what_the_listing_minted.rs`, `tests/all/paginated_listing_census.rs`, `tests/all/issued_page_cursor_is_sized_by_the_service.rs` — all four drive their tables from `state::PAGINATED_LISTINGS`, including the searches listing.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2591` and read `PAGINATED_LISTINGS`: four listings, the fourth `ListPartnerAvailabilitySearches` with the `pas:` cursor tag.
2. Read the doc immediately above `CURSOR_FIELD_SEPARATOR` at `src/state.rs:2606-2610`: the unambiguity argument is stated over "a `ConnectionId`, an `environmentId` of this service's own catalog or an attach-point identifier" — three kinds.
3. Open `src/ops/list_partner_availability_searches.rs:179` and confirm the fourth listing pages over `store.searches_in(&region)`, whose keys are `SearchIdentifier`s (`src/state.rs:406-412`), and hands them to `crate::state::paginate` at `:207`.
4. Grep for the sites that consume the payload: `rg 'cursor_payload|CURSOR_FIELD_SEPARATOR' services/service-com-amazonaws-interconnect-interconnect/src` — `encode_cursor`, `decode_cursor` and `cursor_payload`, all four listings' only route to a token.
5. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every pagination suite passes, because a `SearchIdentifier` really does carry no unit separator — only the census that states why is short of the listing that mints it.
