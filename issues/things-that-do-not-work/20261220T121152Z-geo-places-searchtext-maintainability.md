Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 5dec78e22d76f9a913b8238707777eb05d9100d8

# The "resume the cursor or refuse it" rule is written out twice, once per paginated operation

_Filed: 2026-12-20T12:11:52Z_
_Operation: SearchText | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5dec78e22d76f9a913b8238707777eb05d9100d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two paginated operations each spell out the same rule in full: read `NextToken` through `decode_page_token` for this operation and query fingerprint, treat an absent member as offset 0, and refuse a cursor that does not decode with `REASON_CANNOT_PARSE` / `must_be_valid_token("NextToken")` on the member `NextToken`. The two copies are character-identical apart from the operation's error enum, so a change to how this service reads a cursor back (which fingerprint dimensions take part, which reason or message a bad cursor earns) has to be made in two places and can drift between the operations — exactly the drift the crate avoids elsewhere by stating a rule once (`RangeMemberRule`: "This is the service's ONE statement of how a bounded numeric request member is refused", `src/state.rs:348-357`; `apply_search_area`: "every operation that declares them applies them through here", `src/state.rs:3947-3950`).

A single helper beside `decode_page_token` in `crate::state` — returning `Result<usize, ValidationException>` for `(token, operation, fingerprint)` — would leave every response byte and every existing test unchanged, since both copies already produce the same exception.

## Evidence

Copy 1 — `src/ops/search_text.rs:534-551`:
```
        let offset = match input.next_token.as_deref() {
            None => 0,
            Some(token) => {
                match crate::state::decode_page_token(token, Self::NAME, &fingerprint) {
                    Some(offset) => offset,
                    None => {
                        return Err(SearchTextErrorModeled::ValidationException(
                            crate::state::validation_exception(
                                crate::state::REASON_CANNOT_PARSE,
                                "NextToken",
                                crate::state::must_be_valid_token("NextToken"),
                            ),
                        )
                        .into())
```

Copy 2 — `src/ops/search_nearby.rs:313-330`:
```
        let offset = match input.next_token.as_deref() {
            None => 0,
            Some(token) => {
                match crate::state::decode_page_token(token, Self::NAME, &fingerprint) {
                    Some(offset) => offset,
                    None => {
                        return Err(SearchNearbyErrorModeled::ValidationException(
                            crate::state::validation_exception(
                                crate::state::REASON_CANNOT_PARSE,
                                "NextToken",
                                crate::state::must_be_valid_token("NextToken"),
                            ),
                        )
                        .into())
```

The one-statement convention this crate holds itself to — `src/state.rs:3947-3950`:
```
    /// The area members are modeled the same way wherever they appear, so every
    /// operation that declares them applies them through here: the field path a
    /// refusal names, the containment test, and the reference point `Distance` is
    /// measured from are decided once for the whole service.
```

Tests that pin the behaviour both copies must keep producing: `tests/all/page_token_query_identity.rs::a_next_token_resumes_only_the_filter_that_minted_it`, `tests/all/places_catalog.rs::a_next_token_only_resumes_its_own_query`, `tests/all/opaque_token_spelling.rs`, `tests/all/opaque_token_padding.rs`, and `tests/all/catalog_coverage_and_position_resolution.rs:1098-1113` ("'NextToken' must be a valid token." for both operations).

## Steps to Reproduce

1. Open src/ops/search_text.rs:534-551 and src/ops/search_nearby.rs:313-330 side by side.
2. Observe the two blocks differ only in the error enum name (SearchTextErrorModeled vs SearchNearbyErrorModeled).
3. Note that crate::state already owns decode_page_token, encode_page_token, take_page and query_fingerprint, so the resume-or-refuse step is the only part of the paging rule left duplicated in the handlers.
