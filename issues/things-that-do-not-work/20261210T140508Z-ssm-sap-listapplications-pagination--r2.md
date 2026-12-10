Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: c459fd16864614df9324609e7535c4043f7acd80

# decode_page_token accepts any lowercase-hex token carrying a listing's prefix, so a key the listing never issued resumes a page instead of being refused — and a token-walk then repeats or silently drops items

_Filed: 2026-12-10T14:05:07Z_
_Operation: ListApplications | Class: pagination_

> _Note: this issue was identified against the code base at commit `c459fd16864614df9324609e7535c4043f7acd80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paged listing of this crate goes through `crate::state::page`, whose continuation tokens are read by `decode_page_token`. That function documents that it answers `None` "for anything this listing, over this scope, did not issue", and says the read is "finished by minting the token again from the key it understood and keeping that key only when the token it mints is the one it was given, character for character".

That re-mint check is a TAUTOLOGY for the case it is supposed to catch. `encode_page_token(key, listing)` is `hex::encode(prefix + key)`, and `key` was obtained by stripping exactly that prefix off the token's own decoded bytes, so `encode_page_token(key, listing) == token` holds for EVERY lowercase-hex value whose decoded bytes begin with the prefix, whatever follows it. The only thing the comparison rejects is an alternative RENDERING of the same bytes (the upper/mixed-case hex `hex::decode` also reads) — which is exactly, and only, what `tests/all/page_token_spelling.rs` pins. A token carrying the right prefix and an ARBITRARY key — a key naming a position the listing never handed out — is accepted and used as the cursor.

`page` then applies that key with `skip_while(|(key, _)| key < from)`, so an unissued key silently changes what the caller sees instead of producing the refusal the operation models (`PageError::InvalidToken`, lifted by every handler into the 400 `ValidationException`):

* a key BELOW the position the caller actually reached re-reports items the walk already returned (duplicates), breaking the guarantee `page`'s own doc gives — "a caller that follows tokens to exhaustion sees every item exactly once";
* a key ABOVE every item of the scope answers an empty page with no token and no error, i.e. the listing silently reports nothing — the very harm `tests/all/page_token_scope.rs:28-32` names ("a token one run issued names a key ABOVE everything the other run holds, which is what a listing that accepted it would silently report nothing for") for the cross-scope case this one does not cover.

Reaching it needs no knowledge of the token's internals: truncating a legitimate token by two hex characters (one key byte) leaves valid hex with the prefix intact, so it is accepted with a shortened key. All nine listings of this crate share the helper, so all nine behave this way; `ListApplications` is the first on the checklist whose handler calls it (`src/ops/list_applications.rs:184-194`).

## Evidence

The rule the helper STATES — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4846-4861`:
```rust
/// The inverse of [`encode_page_token`]; `None` for anything this listing, over this
/// scope, did not issue.
///
/// Decoding the bytes is only the first half of reading a token: `::hex::decode` reads
/// renderings [`encode_page_token`] never writes ... so a value whose bytes carry this
/// listing's prefix is not yet a value this listing handed out. The read is finished by
/// minting the token again from the key it understood and keeping that key only when the
/// token it mints is the one it was given, character for character ...
fn decode_page_token(token: &str, listing: Listing<'_>) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let key = decoded.strip_prefix(&listing.token_prefix())?;
    (encode_page_token(key, listing) == token).then(|| key.to_string())
}
```
and the encoder it compares against, `src/state.rs:4842-4844`:
```rust
fn encode_page_token(key: &str, listing: Listing<'_>) -> String {
    ::hex::encode(format!("{}{key}", listing.token_prefix()))
}
```
`key` is `decoded` minus `listing.token_prefix()`, so `format!("{prefix}{key}") == decoded` and the equality on line 4860 can only fail when `token` is not the lower-case hex rendering of its own bytes. Any key at all passes.

What the accepted key then does — `src/state.rs:4783-4818`:
```rust
/// The page holds at most `max_results` items starting at `next_token`, and carries a
/// token only when further items remain — so a caller that follows tokens to exhaustion
/// sees every item exactly once and the paging terminates.
...
    let mut rest = all
        .into_iter()
        .skip_while(|(key, _)| start.as_deref().is_some_and(|from| key.as_str() < from));
```

The refusal that is therefore never reached for such a token — `src/state.rs:4597-4603`:
```rust
pub enum PageError {
    /// `NextToken` was not a token this listing, over the scope the request named,
    /// handed out.
    InvalidToken(String),
}
```
and the handler that lifts it, `src/ops/list_applications.rs:184-194`:
```rust
        let page = crate::state::page(
            matching,
            input.max_results,
            input.next_token.as_deref(),
            crate::state::Listing::Applications { region: &region },
        )
        .map_err(|error| {
            ListApplicationsErrorModeled::ValidationException(
                crate::state::page_validation_exception(&error),
            )
        })?;
```

The crate's own statement of the harm, `tests/all/page_token_scope.rs:28-32`:
```text
//! ... a token one run issued names a key ABOVE everything the other run
//! holds, which is what a listing that accepted it would silently report nothing for.
```

Test coverage — no existing test pins the accepting behaviour, so closing this changes no assertion:
* `tests/all/page_token_spelling.rs:9-22` covers only re-SPELLINGS of an issued token ("every digit re-cased, the first letter re-cased, the last letter re-cased, and alternating letters re-cased"), each checked to "carry the SAME bytes as the issued token".
* `tests/all/page_token_scope.rs:9-21` covers only the same listing over ANOTHER scope and other listing kinds.
* `tests/all/sub_check_results.rs:741-757` — `a_next_token_this_service_did_not_issue_is_refused` — exercises only tokens that do NOT carry this listing's prefix:
```rust
    for token in [
        "not-a-token-at-all-0123".to_string(),
        ::hex::encode("ssmsap:not-a-token:v1:whatever"),
        format!("{sub_check_result_id}{sub_check_result_id}"),
    ] {
```
`NextToken` is modelled `pattern ^.{16,2048}$` with no other constraint, so a mutated hex value is a request the boundary walk accepts and the handler must judge.

## Steps to Reproduce

1. POST /register-application signed for us-east-1 three times, with ApplicationId "APP1", "APP2" and "APP3" (ApplicationType "HANA", Instances ["i-0123456789abcdef0"], Sid "HDB", SapInstanceNumber "00", Credentials [{"DatabaseName":"HDB","CredentialType":"ADMIN","SecretId":"sap/hdb/admin"}])
2. POST /list-applications {"MaxResults":1} — the page reports APP1 and hands out a NextToken, which is hex("ssmsap:applications:v1:9:us-east-1APP2")
3. Drop the LAST TWO hex characters of that token (removing the final byte of its key) and POST /list-applications {"MaxResults":1,"NextToken":"<truncated token>"}. Expected per src/state.rs:4846-4847 and src/state.rs:4597-4602: a 400 ValidationException naming the NextToken, because this is not a value the listing handed out. Actual: 200, and the page re-reports APP1 — the key decoded to "APP", which no item of the listing is keyed by, so the walk repeats an item it already returned, contradicting the once-only guarantee at src/state.rs:4786-4788
4. POST /list-applications {"MaxResults":1,"NextToken":"<hex of \"ssmsap:applications:v1:9:us-east-1ZZZZ\">"} — a prefix-carrying token with a key no application is keyed by. Expected: the same 400. Actual: 200 with an empty Applications list and no NextToken, so the listing silently reports nothing for a token it never issued
5. Repeat step 3 against any other paged listing of the service (/list-components, /list-databases, /list-operations, /list-operation-events, /list-configuration-check-operations, /list-configuration-check-definitions, /list-sub-check-results, /list-sub-check-rule-results): all nine share crate::state::page, so each accepts a mutated token the same way
