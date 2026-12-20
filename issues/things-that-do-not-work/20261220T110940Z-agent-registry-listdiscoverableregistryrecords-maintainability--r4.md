Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: d348ddaa332adbddacd2038927282da48617fd37

# The opaque pagination-token payload framing is implemented twice, and the list read's refusal depends on the search read's copy

_Filed: 2026-12-20T11:09:40Z_
_Operation: ListDiscoverableRegistryRecords | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d348ddaa332adbddacd2038927282da48617fd37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both paginated reads of this crate mint and parse their `nextToken` payload with the SAME rule — a version tag, then colon-separated fields, then "anything of another shape is `NotIssued`" — but that rule is written twice, in two modules, behind two private `TOKEN_PREFIX` constants and two separate `TokenRefusal::NotIssued` variants.

The shared half (`mint`/`payload`/`not_issued`/`not_resumable`) is already factored into `crate::state::page_tokens`; only the framing is duplicated. That duplication is load-bearing rather than cosmetic: the list read's own doc comment states that what keeps a SEARCH payload from being misread as a list position is the SHAPE of the payload the OTHER module writes. So the list read's refusal is correct only as long as the two copies agree on the version tag and on the field layout — a dependency that nothing in either module enforces, because the two spellings live apart and each declares its own prefix constant.

The fix is to move the framing (tag + field count + the `NotIssued` verdict) into `crate::state::page_tokens`, beside the `mint`/`payload` pair the two reads already share, and have both reads frame and un-frame their field lists through it. The payload bytes, the minted tokens and every refusal stay byte-for-byte identical, so no response and no existing test changes.

## Evidence

COPY 1 — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:321-323:
```
/// Version tag inside the opaque pagination token, so a token in any other shape is
/// refused rather than misread as a record id.
const TOKEN_PREFIX: &str = "v1:";
```
and the mint/parse pair that frames it — same file, :345:
```
    crate::state::page_tokens::mint(key, &format!("{TOKEN_PREFIX}{registry_id}:{last_record_id}"))
```
same file, :371-378:
```
    let decoded = crate::state::page_tokens::payload(key, token).ok_or(TokenRefusal::NotIssued)?;
    let (named_registry, record_id) = decoded
        .strip_prefix(TOKEN_PREFIX)
        .and_then(|position| position.split_once(':'))
        .ok_or(TokenRefusal::NotIssued)?;
    if !is_registry_id(named_registry) || record_id.contains(':') {
        return Err(TokenRefusal::NotIssued);
    }
```

COPY 2 — services/service-com-amazonaws-agentregistry-agentregistry/src/state/search_page.rs:39-41:
```
/// Version tag inside the opaque token, so a string in any other shape is refused rather
/// than misread as a position in a result set.
const TOKEN_PREFIX: &str = "v1:";
```
same file, :189-192:
```
    page_tokens::mint(
        key,
        &format!("{TOKEN_PREFIX}{}:{served}:{}", page.expires_at, of.as_str()),
    )
```
same file, :151-160:
```
    let decoded = page_tokens::payload(key, token).ok_or(TokenRefusal::NotIssued)?;
    let payload = decoded
        .strip_prefix(TOKEN_PREFIX)
        .ok_or(TokenRefusal::NotIssued)?;
    let mut parts = payload.split(':');
    let (Some(expires_at), Some(served), Some(fingerprint), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(TokenRefusal::NotIssued);
    };
```

THE CROSS-DEPENDENCY THE TWO COPIES CARRY — list_discoverable_registry_records.rs:359-362:
```
/// A payload the store wrote for the sibling search read is neither: both reads mint under
/// the same version tag, so what tells this read's position from that one is its SHAPE — a
/// registry id and one record of it ([`is_registry_id`], and no further field) — and a payload
/// of any other shape names no position of this walk at all.
```
So the list read's `NotIssued` verdict for a search token is decided by a layout declared in the OTHER module, while each module declares its own `TOKEN_PREFIX` and its own `TokenRefusal::NotIssued` (list_discoverable_registry_records.rs:399-407 vs search_page.rs:105-116).

THE FRAMING IS ALREADY TREATED AS ONE CONCERN — services/service-com-amazonaws-agentregistry-agentregistry/src/state/page_tokens.rs:116-123, whose test enumerates BOTH payload forms side by side in the module the two reads share:
```
        // The payload forms this service's two reads carry: a list position (a registry and
        // a record id), a search position (an expiry, a count and a fingerprint), and the
        // edge forms of either — empty, and one field only.
        for case in [
            "",
            "v1:",
            "v1:abc123def456:rec000000001",
            "v1:1800000000:5:0123456789abcdef",
        ] {
```

TEST COVERAGE that must stay unchanged by the fold: `page_tokens::tests::a_payload_is_read_back_only_under_the_key_that_minted_it` and `a_token_that_is_not_this_services_rendering_names_no_payload` (src/state/page_tokens.rs:105-176); the refused-token tables of tests/all/registry_read_refusals.rs (rule 9, lines 49-55: "a `nextToken` this service never ISSUED and one it DID issue that the request may not resume with are two classes of mistake ... over both paginated reads, every form of a value no read issued"); and the tampered-token rows of tests/all/discovery_read_path.rs (helper `tampered` at :1863, used by the token tests at :1915 and :1988).

## Steps to Reproduce

1. Open services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs and read `TOKEN_PREFIX` (:323), `encode_next_token` (:340-346) and `decode_next_token` (:366-383).
2. Open services/service-com-amazonaws-agentregistry-agentregistry/src/state/search_page.rs and read `TOKEN_PREFIX` (:41), `token` (:183-193) and `resume_at` (:143-175).
3. Observe that both spell the same framing rule — strip the version tag, split on ':', require an exact field count, and answer `TokenRefusal::NotIssued` for anything else — with two private prefix constants and two private `TokenRefusal` enums, while the authenticator/mint/parse half they both call is already shared in src/state/page_tokens.rs.
4. Read list_discoverable_registry_records.rs:359-362, which states that the list read tells its own position from the search read's only by that other module's payload SHAPE: changing search_page.rs's tag or field layout silently changes which refusal the list read gives, with no compile error and no single place that states the framing.
