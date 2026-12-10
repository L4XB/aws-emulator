Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 610c7aa29c89a9c4879816d3d4c72e6fcb4b7e6f

# Render the session name's UUID through service-common's one v4-UUID renderer instead of this crate's hand-rolled bit masks

_Filed: 2026-12-08T03:41:14Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `610c7aa29c89a9c4879816d3d4c72e6fcb4b7e6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::random_uuid` hand-writes the version-4 UUID layout: the group boundaries (`matches!(index, 4 | 6 | 8 | 10)` pushing a hyphen) and the version/variant bit masks (`6 => (byte & 0x0f) | 0x40`, `8 => (byte & 0x3f) | 0x80`). The workspace crate this service already depends on publishes exactly that rendering for exactly this use — `service_common::uuid_from_random_bytes`, which takes the caller's own 16 opaque bytes and renders them through the maintained `uuid` crate, deliberately leaving the random source with the caller.

So the stated reason for the local copy ("this crate's ids need to be unique within one emulator process, not reproducible") is preserved by the shared helper: `random_bytes(16)` stays the source and only the layout moves. What the copy adds is a second place where the masks and the group boundaries are spelled out, which is what the shared helper's doc names as the drift risk.

The fix is `::service_common::uuid_from_random_bytes(bytes)` over the same `random_bytes(16)`, deleting the loop. The rendered text is the same canonical lowercase hyphenated v4 UUID, so no response and no existing test changes.

## Evidence

The hand-rolled copy — `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:1338-1358`:
```
/// Rendered here from [`random_bytes`] rather than taken from a generator crate, because
/// this crate's ids need to be unique within one emulator process, not reproducible, and
/// the version and variant nibbles are the only structure a v4 UUID has.
pub fn random_uuid() -> String {
    let bytes = random_bytes(16);
    let mut hex = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            hex.push('-');
        }
        // Version 4 in the high nibble of byte 6, variant 0b10 in the high bits of
        // byte 8, as a random UUID renders them.
        let byte = match index {
            6 => (byte & 0x0f) | 0x40,
            8 => (byte & 0x3f) | 0x80,
            _ => *byte,
        };
        write!(&mut hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}
```

The shared helper that replaces it, in a crate this service already depends on (`Cargo.toml:16`, `service-common = { path = "../common" }`) — `services/common/src/lib.rs:1304-1322`:
```
/// For an identifier a service MINTS in that form, out of 16 opaque bytes the service
/// itself produced. The bytes stay the caller's: this RENDERS them rather than
/// generating them, so a service keeps whatever unpredictability its own state module
/// documents and takes only the layout from here.
///
/// Both halves of that layout belong to the maintained `uuid` crate — one call writes
/// the version and variant bits, the other the text form — so no service has to spell
/// out the bit masks or the group boundaries, which is exactly where a second copy
/// drifts into producing something that is no longer a UUID.
///
/// Service crates still carrying their own copy of those masks and that `format!` are
/// to be migrated onto this one, and nothing new should write another.
#[must_use]
pub fn uuid_from_random_bytes(bytes: [u8; 16]) -> String {
    ::uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}
```
and `services/common/src/lib.rs:47` declares it "the one rendering of 16 opaque bytes as a version-4 UUID".

Tests that cover the rendered value and must stay green unchanged: `services/service-com-amazonaws-eksauth-eksauthfrontend/tests/all/assume_role_for_pod_identity.rs:245-253` (`is_uuid`, "the canonical hyphenated form (8-4-4-4-12 hex characters)") asserted at `:328-334` inside `every_seeded_association_exchanges_its_token_for_credentials_from_state`; `tests/all/assumed_role_user_id.rs:468` and `tests/all/assumed_role_user_is_the_session_identity.rs:237` assert the same `eks-<cluster>-<pod>-<uuid>` session name. The shared helper's own form is pinned by `services/common/src/lib.rs:3000` `sixteen_bytes_render_as_a_canonical_version_4_uuid`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:1341-1358` and read the hyphen placement and the two bit masks spelled out in the loop.
2. Open `services/common/src/lib.rs:1316-1322` and observe `uuid_from_random_bytes([u8; 16])` renders the identical layout through `uuid::Builder::from_random_bytes(..).into_uuid().hyphenated()`, and `:1314-1315` asks crates carrying their own copy of those masks to migrate onto it.
3. Confirm the dependency is already declared: `services/service-com-amazonaws-eksauth-eksauthfrontend/Cargo.toml:16` `service-common = { path = "../common" }`.
4. Confirm the random source need not change: `random_uuid` feeds the helper the same `random_bytes(16)` (`state.rs:1383-1392`), so the unpredictability `state.rs:1371-1382` documents is untouched.
5. Run the crate's integration tests — `tests/all/assume_role_for_pod_identity.rs` (`is_uuid` at `:247`), `tests/all/assumed_role_user_id.rs:468`, `tests/all/assumed_role_user_is_the_session_identity.rs:237` — and observe they assert only the canonical form the shared renderer produces, so the substitution changes no response.
