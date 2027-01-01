Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4c968defae1b088c31cad64b56580ae5c6f9370a

# state.rs's Authorization census names two homes of the grammar-then-account order while four exist, omitting screen_approval_team_arn (six handlers) and screen_session_arn (two) — the eight the module says it owns the rule for

_Filed: 2026-12-27T15:02:36Z_
_Operation: GetApprovalTeam | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4c968defae1b088c31cad64b56580ae5c6f9370a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s "# Authorization" section opens by claiming ownership of the rule — "This module also owns this service's authorization rules, so every handler states them the same way and decides them BEFORE it resolves a resource" — and its first bullet is the place the crate states WHERE the ordered ARN screen (grammar 400, then account boundary 403) is applied. It names two homes: "[`screen_resource_arn`] is that order for the `ResourceArn` member, and [`screen_identity_source_arn`] for the member that ADDRESSES an identity source".

Four functions apply that order, and the two the census omits cover more handlers than the two it names. `addressed_arn::screen_addressed_arn` is the shared implementation; `screen_approval_team_arn` wraps it for the six handlers that address an approval team (`GetApprovalTeam`, `UpdateApprovalTeam`, `StartActiveApprovalTeamDeletion`, `StartApprovalTeamBaseline`, `DeleteInactiveApprovalTeamVersion`, `ListSessions`) and `screen_session_arn` for the two addressed by a session ARN (`GetSession`, `CancelSession`). That is eight of the fifteen handlers that apply the order — and `service.rs` points the reader straight at them for this very rule, while the census those handlers are supposed to be governed by does not mention either screen.

Nothing behavioural follows — all four screens apply the identical order, and `addressed_arn.rs`'s own header numbers it — but the Authorization census is what a maintainer reads before adding an ARN-addressed operation or moving an authorization decision, and this crate has already had to fix the refusal ORDER on several operations (`cancel_session.rs`'s header still states it backwards). A census that enumerates two of four homes tells that reader the other eight handlers' screens are somebody else's rule. Stating the membership once — naming `addressed_arn::screen_addressed_arn` as the shared order and the three wrappers over it — leaves every response and every test unchanged.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:212-223`:
```
//! # Authorization
//!
//! This module also owns this service's authorization rules, so every handler states
//! them the same way and decides them BEFORE it resolves a resource:
//!
//! * [`authorize_resource_arn`] — an operation that identifies its resource by ARN is
//!   refused with `AccessDeniedException` (403) when that ARN is outside the caller's
//!   own account, whatever is stored under it. The decision is read off the ARN's own
//!   account field, so it is made before anything about the resource that ARN names —
//!   including whether its resource id is one this service could have minted — is read:
//!   [`screen_resource_arn`] is that order for the `ResourceArn` member, and
//!   [`screen_identity_source_arn`] for the member that ADDRESSES an identity source.
```

The two homes it omits, `src/state/addressed_arn.rs:282-292` (the shared order) with its two wrappers at `:302-310` and `:317-319`:
```
pub fn screen_addressed_arn(
    action: &str,
    arn: &str,
    grammar: impl Fn(&str) -> bool,
    malformed: impl FnOnce() -> ValidationException,
) -> Result<(), ResourceArnRefusal> {
    if !grammar(arn) {
        return Err(ResourceArnRefusal::Invalid(malformed()));
    }
    authorize_resource_arn(action, arn).map_err(ResourceArnRefusal::Denied)?;
    Ok(())
}
```
and its own header saying it is the same order, `src/state/addressed_arn.rs:42-46`:
```
//! A member whose ARN names one of this service's own account-owned resources is
//! read through the ordered screen [`screen_addressed_arn`] fixes — the ARN grammar (400)
//! before the account boundary (403) — the same order [`super::screen_resource_arn`]
//! applies, …
```

The eight handlers the census leaves unassigned — `grep -rn 'screen_approval_team_arn(\|screen_session_arn(' src/ops/`:
- `src/ops/get_approval_team.rs:197`, `src/ops/update_approval_team.rs:258`, `src/ops/start_active_approval_team_deletion.rs:241`, `src/ops/start_approval_team_baseline.rs:182`, `src/ops/delete_inactive_approval_team_version.rs:342`, `src/ops/list_sessions.rs:234` (`screen_approval_team_arn`)
- `src/ops/get_session.rs:223`, `src/ops/cancel_session.rs:199` (`screen_session_arn`)

against the five the census does cover (`screen_resource_arn`): `src/ops/tag_resource.rs:189`, `src/ops/untag_resource.rs:172`, `src/ops/list_tags_for_resource.rs:173`, `src/ops/get_resource_policy.rs:195`, `src/ops/list_resource_policies.rs:196`; and the two for `screen_identity_source_arn`: `src/ops/get_identity_source.rs:222`, `src/ops/delete_identity_source.rs:261`.

The crate pointing AT the omitted screens for this exact rule, `src/service.rs:143-147`:
```
/// The operations that identify their resource BY ARN (`GetApprovalTeam`,
/// `UpdateApprovalTeam`, `StartActiveApprovalTeamDeletion`, …) are deliberately NOT here:
/// their authorization decision reads a value out of the request (the ARN's account
/// field), so it belongs after the request is read — it is
/// [`crate::state::authorize_resource_arn`], applied in each of those handlers.
```

Test coverage the fix must leave untouched: `tests/all/approval_team_arn_refusal_wording.rs`, `tests/all/resource_arn_reads.rs`, `tests/all/session_arn_nondisclosure.rs`, `tests/all/identity_source_arn_addressing.rs` and `tests/all/authorization_gate.rs` pin the grammar-before-account order and the 403 on every one of these members; a documentation-only consolidation changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:212-223`: the module claims to own this service's authorization rules and names the homes of the grammar-then-account order as `screen_resource_arn` (for `ResourceArn`) and `screen_identity_source_arn` (for the identity-source-addressed member).
2. Run `grep -rn 'authorize_resource_arn(' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/`: three functions call it — `screen_resource_arn` (`state.rs:4664`), `screen_identity_source_arn` (`state.rs:2786`) and `addressed_arn::screen_addressed_arn` (`state/addressed_arn.rs:291`), the last of which the census never mentions.
3. Read `src/state/addressed_arn.rs:302-310` and `:317-319`: `screen_approval_team_arn` and `screen_session_arn` are both `screen_addressed_arn`, so they apply the identical order.
4. Run `grep -rn 'screen_approval_team_arn(\|screen_session_arn(' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/`: eight handlers apply the order through the two omitted screens (`get_approval_team.rs:197`, `update_approval_team.rs:258`, `start_active_approval_team_deletion.rs:241`, `start_approval_team_baseline.rs:182`, `delete_inactive_approval_team_version.rs:342`, `list_sessions.rs:234`, `get_session.rs:223`, `cancel_session.rs:199`) against the seven the census covers.
5. Read `src/service.rs:143-147`: it sends the reader to those same ARN-addressed handlers for this rule, while the census in the module that owns the rule lists neither screen they use.
