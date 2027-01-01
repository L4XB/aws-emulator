Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# AcceptPrimaryEmailUpdate drops RequesterComment: the approval session it starts carries no comment

_Filed: 2026-12-27T17:34:20Z_
_Operation: AcceptPrimaryEmailUpdate | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AcceptPrimaryEmailUpdateRequest` declares four members. The handler reads three of them (`AccountId` for the account-target resolution, `PrimaryEmail` for the must-match comparison, `Otp` for the passcode comparison) and silently drops the fourth: `RequesterComment` is never read, never compared and never stored.

The member's own documentation ties it to the record this very handler creates: accepting an update on an account protected by multi-party approval "starts an approval session for the associated team, and the approvers see this comment with the approval request". The handler does start exactly that session (`PrimaryEmailApprovalSession`, via `update.accept_pending_approval(session_arn, now)`), but the session record it writes holds only the session ARN, a status and the due instant — there is no field for the comment the request carried, so the comment the model says accompanies the approval request is lost at the request boundary.

This is the one remaining copy of the dropped-`RequesterComment` hole in this crate that is not already covered: the open issue `20261227T155223Z-account-putmpaconfiguration-validation` covers the member on `PutMpaConfiguration` / `DeleteMpaConfiguration` (where dropping it additionally breaks `ClientToken` idempotency) and names only `src/ops/types/put_mpa_configuration_types.rs:20` and `src/ops/types/delete_mpa_configuration_types.rs:18`; the third declaration, `src/ops/types/accept_primary_email_update_types.rs:20`, belongs to a different operation and a different stored record (`PrimaryEmailApprovalSession`, not `MpaConfigurationRequest`), so its fix does not reach this one.

Impact is limited — no modelled output of this service reports the comment back — hence LOW.

## Evidence

Model, `smithy_query(query="doc", shape="AcceptPrimaryEmailUpdateRequest", member="RequesterComment")`:
  "An optional comment, up to 200 characters. When multi-party approval protects the account, accepting the update starts an approval session for the associated team, and the approvers see this comment with the approval request."
(`RequesterComment`, `@length(max: 200)`, `@sensitive` — `smithy_query(query="operation", operation="AcceptPrimaryEmailUpdate")`.)

The member exists on the deserialized input — `services/service-com-amazonaws-account-account/src/ops/types/accept_primary_email_update_types.rs:16-21`:
```rust
pub struct AcceptPrimaryEmailUpdateInput {
    pub account_id: Option<String>,
    pub primary_email: String,
    pub otp: String,
    pub requester_comment: Option<String>,
}
```

…and is read by nothing: `grep -r requester_comment services/service-com-amazonaws-account-account/src` returns only the three generated input-struct declarations (`accept_primary_email_update_types.rs:20`, `put_mpa_configuration_types.rs:20`, `delete_mpa_configuration_types.rs:18`) — no handler and no state module mentions it.

The session the comment is documented to travel with IS created here — `services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs:350-360`:
```rust
        let mpa_session_arn = match approval_team {
            Some(team) => {
                let session_arn = team.new_session_arn();
                update.accept_pending_approval(session_arn.clone(), now);
                Some(session_arn)
            }
```
and the record it writes has no slot for a comment — `services/service-com-amazonaws-account-account/src/state/mpa.rs:387-398`:
```rust
pub struct PrimaryEmailApprovalSession {
    /// The session's ARN, minted for the team protecting the organization.
    pub session_arn: String,
    /// One of `PrimaryEmailMpaSessionStatus`'s values; see
    /// [`PENDING_APPROVAL_SESSION_STATUS`].
    pub status: String,
    /// The instant this session's decision is DUE, ...
    pub approves_at: Option<SystemTime>,
}
```
(`accept_pending_approval` takes only the ARN and the instant — `src/state.rs:982`: `pub fn accept_pending_approval(&mut self, session_arn: String, now: SystemTime)`.)

Test coverage today: `grep -r RequesterComment services/service-com-amazonaws-account-account/tests` matches only `tests/all/account_settings.rs:1091` and `:1225`, both MPA-configuration bodies. No suite sends `RequesterComment` to `/acceptPrimaryEmailUpdate`, so the drop is unpinned; `tests/all/primary_email_update_acceptance.rs` exercises the acceptance without ever carrying the member.

## Steps to Reproduce

1. Boot the emulator and enable multi-party approval on the calling account (POST /putMpaConfiguration with a valid MpaApprovalTeamArn and ProtectedActionsVersion V1, then wait past the approval span so GetMpaConfiguration reports the team).
2. POST /startPrimaryEmailUpdate with {"PrimaryEmail": "new.owner@example.com"} and read the minted one-time passcode out of the store (the suites do this through state::service_state).
3. POST /acceptPrimaryEmailUpdate with {"PrimaryEmail": "new.owner@example.com", "Otp": "<that passcode>", "RequesterComment": "rotating the root user mailbox"} — answers 200 with Status PENDING_APPROVAL and an MpaSessionArn.
4. Inspect the stored approval session (Account::primary_email_update -> PrimaryEmailUpdate::mpa, a PrimaryEmailApprovalSession): it holds the session ARN, status and due instant only — the submitted comment was discarded at the boundary and is recorded nowhere, although the member's documentation states the approvers see it with the approval request this call started.
5. Repeat the acceptance with the comment omitted entirely: the stored session and every response are byte-identical, confirming the member governs nothing.
