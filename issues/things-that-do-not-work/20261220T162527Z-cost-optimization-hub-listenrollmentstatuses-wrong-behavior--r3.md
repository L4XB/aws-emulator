Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: 99e89bc232d6a1456f0b60741ea33bc66be53f47

# ListEnrollmentStatuses reports includeMemberAccounts to a caller it refuses the organization view to

_Filed: 2026-12-20T16:25:27Z_
_Operation: ListEnrollmentStatuses | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `99e89bc232d6a1456f0b60741ea33bc66be53f47`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListEnrollmentStatuses` fills the response member `includeMemberAccounts` from the calling account's stored enrollment flag with no condition on the caller being the organization's management account:

```rust
let include_member_accounts = store
    .enrollments
    .get(caller)
    .and_then(|enrollment| enrollment.include_member_accounts);
```

The model conditions that member on exactly that, and the crate itself conditions both the flag's EFFECT and the organization view on it:

* `UpdateEnrollmentStatus` only widens the write to the organization's accounts when the caller is the management account (`whole_organization = include_member_accounts == Some(true) && store.is_management_account(&account_id)`), yet stores `Some(true)` on the caller's record regardless;
* the very same `ListEnrollmentStatuses` answers `AccessDeniedException` (403) — "your account is not the management account of the organization" — to that same caller when it asks for the organization with `includeOrganizationInfo`.

So one 200 response tells a non-management caller `includeMemberAccounts: true` (member accounts are included) while `items` carries nothing but that caller's own record, and the next call for the organization is refused on the grounds that the caller is not the management account. The crate already has the pattern for an organization-scoped member read by a non-owner: `effective_preferences` strips `memberAccountDiscountVisibility` unless the caller owns it. This read applies no such gate.

## Evidence

Smithy, `ListEnrollmentStatusesResponse$includeMemberAccounts` (`smithy_query(query="doc", shape="ListEnrollmentStatusesResponse", member="includeMemberAccounts")`):

> "The enrollment status of all member accounts in the organization **if the account is the management account or delegated administrator**."

Handler, with no such condition — services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/ops/list_enrollment_statuses.rs:198-201:

```rust
let include_member_accounts = store
    .enrollments
    .get(caller)
    .and_then(|enrollment| enrollment.include_member_accounts);
```

The same operation refuses the organization view to that caller — list_enrollment_statuses.rs:189-196 and 259-264:

```rust
Err(crate::state::OrganizationViewRequired) => return Err(not_an_organization_view())
...
fn not_an_organization_view() -> ListEnrollmentStatusesError {
    ListEnrollmentStatusesErrorModeled::AccessDeniedException(AccessDeniedException {
        message: crate::service::organization_view_denied(),
    })
```

with the message, src/service.rs:415-419: `"Cannot get enrollment statuses for member accounts of the organization. This is because your account is not the management account of the organization."`

The write gates the flag's effect on the same fact but stores it anyway — src/ops/update_enrollment_status.rs:214-215 and 246:

```rust
let whole_organization = include_member_accounts == Some(true)
    && store.is_management_account(&account_id);
...
    record.include_member_accounts = include_member_accounts;
```

The crate's own treatment of the sibling organization-scoped member — src/state.rs:1316-1330:

```rust
/// `memberAccountDiscountVisibility` is the organization's own preference
/// rather than this account's, so it is reported to the account that owns it
/// alone ... every other account is reported the record without that member.
pub fn effective_preferences(&self, account_id: &str) -> Preferences {
    ...
    if !self.owns_member_account_discount_visibility(account_id) {
        effective.member_account_discount_visibility = None;
    }
```

Test coverage: tests/all/organization_enrollment.rs:113-117 pins the reported flag for the MANAGEMENT-account caller only (`"expected the caller's stored member-account flag"`). The non-management caller is driven by `the_member_account_flag_moves_nobody_else_for_a_standalone_account` (tests/all/organization_enrollment.rs:249-293), which asserts only the stored statuses and never inspects `includeMemberAccounts`, so this response member is unpinned for that caller.

## Steps to Reproduce

1. Boot the emulator with the default Cost Optimization Hub store (no organization recorded, so the caller is not a management account: src/state.rs:1296 `organization_management_account_id: None`).
2. POST `X-Amz-Target: CostOptimizationHubService.UpdateEnrollmentStatus` with `{"status":"Active","includeMemberAccounts":true}` — 200; the flag is stored on the caller's record (update_enrollment_status.rs:246) but the write addresses the caller alone (update_enrollment_status.rs:214-215).
3. POST `CostOptimizationHubService.ListEnrollmentStatuses` with `{"includeOrganizationInfo":false}` — 200 with `includeMemberAccounts: true` and `items` holding only the caller's account.
4. POST `CostOptimizationHubService.ListEnrollmentStatuses` with `{"includeOrganizationInfo":true}` — 403 `AccessDeniedException` "…your account is not the management account of the organization".
5. Compare: step 3 reports that member accounts are included to the same caller step 4 refuses the organization to, and the model qualifies the member with "if the account is the management account or delegated administrator".
