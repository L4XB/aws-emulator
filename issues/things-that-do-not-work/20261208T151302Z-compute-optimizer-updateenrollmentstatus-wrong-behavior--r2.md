Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 75570f9d969479a0f2055b1f8af5cd11df5931c9

# No response of this API can ever report the account's status as Pending, although the model says Pending is returned in the response of an enrollment update — and the crate already derives exactly that condition for the member rows

_Filed: 2026-12-08T15:13:02Z_
_Operation: UpdateEnrollmentStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `75570f9d969479a0f2055b1f8af5cd11df5931c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateEnrollmentStatus` restricts `status` to `Active`/`Inactive` (correctly, per its own member doc) and then stores and answers EXACTLY that value, with a `statusReason` derived from it by `crate::state::enrollment_status_reason`, which only ever returns one of two sentences ("The account is opted in …" / "The account is opted out …"). Consequently no response of this operation — and no `GetEnrollmentStatus` read of the record it wrote — can ever carry `Pending`, and the account's `statusReason` can never be the reason the model's own example gives for `Pending`.

The model states the opposite twice: `UpdateEnrollmentStatusRequest$status` says the Pending/Failed options "are returned in the response of a request to update the enrollment status of an account", and both `UpdateEnrollmentStatusResponse$statusReason` and `GetEnrollmentStatusResponse$statusReason` give the example "an account might show a status of Pending because member accounts of an organization require more time to be enrolled in the service."

This is not behaviour the crate never attempts: the crate ALREADY implements precisely that condition and its wording for the member accounts' own rows. `MemberAccountEnrollment::enroll` stamps `pending_until = now + MEMBER_ENROLLMENT_DELAY`, `status_at` reports `STATUS_PENDING` while that is in flight, and `to_status` reports `MEMBER_ENROLLMENT_PENDING_REASON` = "Member accounts of the organization require more time to be enrolled in the service." — the model sentence, quoted verbatim in the crate. So a management account that calls `UpdateEnrollmentStatus(status=Active, includeMemberAccounts=true)` is answered `status: "Active"` / `statusReason: "The account is opted in to Compute Optimizer."`, and `GetEnrollmentStatus` immediately reports the same, while at that very instant `GetEnrollmentStatusesForOrganization` reports EVERY member account as `Pending` with the "require more time to be enrolled" reason and `numberOfMemberAccountsOptedIn` is `0`. The one condition the model names as making the ACCOUNT's status `Pending` is held in the store, derived for the member rows, and never reflected in the account's own record.

## Evidence

The model sentence that states the behaviour — smithy_query(query="doc", shape="com.amazonaws.computeoptimizer#UpdateEnrollmentStatusRequest", member="status"), also reproduced in the handler's own generated header at services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/update_enrollment_status.rs:74-76:
```
//!   Optimizer in the Compute Optimizer User Guide. Inactive - Opts out your account from the
//!   Compute Optimizer service. Your account's recommendations and related metrics data will
//!   be deleted from Compute Optimizer after you opt out. The Pending and Failed options
//!   cannot be used to update the enrollment status of an account. They are returned in the
//!   response of a …
```
and `UpdateEnrollmentStatusResponse$statusReason` — update_enrollment_status.rs:82-84:
```
//! * `statusReason` (StatusReason) — The reason for the enrollment status of the account. For
//!   example, an account might show a status of Pending because member accounts of an
//!   organization require more time to be enrolled in the service.
```
(the same sentence on `GetEnrollmentStatusResponse$statusReason` — src/ops/get_enrollment_status.rs:67-69).

The handler code that does the opposite — src/ops/update_enrollment_status.rs:236-242:
```
        let now = crate::state::now_secs();
        let enrollment = &mut guard.enrollment;
        enrollment.status = input.status.clone();
        enrollment.status_reason = Some(crate::state::enrollment_status_reason(&input.status));
        enrollment.last_updated_timestamp = Some(::aws_smithy_types::DateTime::from_secs_f64(now));
        let status = enrollment.status.clone();
        let status_reason = enrollment.status_reason.clone();
```
with `input.status` already narrowed to Active|Inactive at update_enrollment_status.rs:196-198:
```
        if input.status != crate::state::STATUS_ACTIVE
            && input.status != crate::state::STATUS_INACTIVE
        {
```
and the only two reasons the account's record can hold — src/state.rs:379-385:
```
pub fn enrollment_status_reason(status: &str) -> String {
    if status == STATUS_ACTIVE {
        "The account is opted in to Compute Optimizer.".to_string()
    } else {
        "The account is opted out of Compute Optimizer.".to_string()
    }
}
```
so the answer and the read-back are that stored value verbatim — src/ops/get_enrollment_status.rs:197-201:
```
        Ok(GetEnrollmentStatusOutput {
            status: Some(enrollment.status),
            status_reason: enrollment.status_reason,
```

The SAME crate already derives the condition the model names, for the member rows — src/state.rs:409-421:
```
/// How long a member account the management account has just enrolled reports
/// [`STATUS_PENDING`] for, before it reports the status that call asked for.
///
/// A member account's enrollment does not take effect at the instant the management
/// account's call returns — "an account might show a status of `Pending` because member
/// accounts of an organization require more time to be enrolled in the service"
/// (`AccountEnrollmentStatus$statusReason`) — and AWS documents no duration for it, so this
/// is the emulator's own span.
pub const MEMBER_ENROLLMENT_DELAY: Duration = Duration::from_millis(500);
```
src/state.rs:425-426:
```
pub const MEMBER_ENROLLMENT_PENDING_REASON: &str =
    "Member accounts of the organization require more time to be enrolled in the service.";
```
src/state.rs:468-487:
```
    pub fn enroll(&mut self, status: &str, now: f64) {
        self.status = status.to_string();
        self.status_reason = Some(enrollment_status_reason(status));
        self.last_updated_timestamp = Some(DateTime::from_secs_f64(now));
        self.pending_until = Some(now + MEMBER_ENROLLMENT_DELAY.as_secs_f64());
    }
...
    pub fn status_at(&self, now: f64) -> &str {
        if self.is_pending_at(now) {
            STATUS_PENDING
        } else {
            &self.status
        }
    }
```
and the write this very handler performs for them — src/ops/update_enrollment_status.rs:253-257:
```
        if input.include_member_accounts {
            guard
                .organization_members
                .enroll_all(membership.member_account_ids(), &status, now);
        }
```
The account's own `Enrollment` has no counterpart of `status_at`/`pending_until` (src/state.rs:290-299 declares only `status`, `status_reason`, `last_updated_timestamp`).

Test coverage — nothing pins the current answer for the case in question:
* tests/all/organization_enrollment_statuses.rs:558-582 reads `GetEnrollmentStatus` at exactly the instant every member row is the transient `Pending` and asserts ONLY `numberOfMemberAccountsOptedIn == 0`; the account's own `status` is never asserted there.
* its `update_enrollment` helper asserts only the HTTP status — tests/all/organization_enrollment_statuses.rs:161-165: `assert_eq!(http_status, 200, ...)`.
* tests/all/enrollment_and_preferences.rs:97-118 does pin `updated["status"] == wanted` and the read-back, but only over rows its own comment marks accepted, and that fixture is a STANDALONE account (`let router = emulator();` at :38) for which every `includeMemberAccounts: true` row is refused (:67-74, :84-95) — so no accepted row of that suite includes member accounts.
* tests/all/include_member_accounts.rs:332-339 asserts the MEMBER rows are `"Active" || "Pending"`, and its `enrollment()` helper (:177-184) asserts only HTTP 200 and later reads `memberAccountsEnrolled` (:305-311), never the account's own `status`.

## Steps to Reproduce

1. Boot the emulator with the Compute Optimizer and AWS Organizations services mounted, and record an organization whose management account is the emulator's own account with at least one member account (as tests/all/organization_enrollment_statuses.rs does via record_organization_accounts).
2. Call UpdateEnrollmentStatus with body {"status": "Active", "includeMemberAccounts": true}.
3. Observe HTTP 200 with {"status": "Active", "statusReason": "The account is opted in to Compute Optimizer."} — a response that can never carry Pending, although UpdateEnrollmentStatusRequest$status says Pending "[is] returned in the response of a request to update the enrollment status of an account".
4. Immediately (within crate::state::MEMBER_ENROLLMENT_DELAY) call GetEnrollmentStatusesForOrganization with {"maxResults": 100}: every member row reports status "Pending" with statusReason "Member accounts of the organization require more time to be enrolled in the service."
5. Immediately call GetEnrollmentStatus: it reports status "Active", statusReason "The account is opted in to Compute Optimizer." and numberOfMemberAccountsOptedIn 0 — the account shows the settled status and the opted-in reason while the very condition UpdateEnrollmentStatusResponse$statusReason/GetEnrollmentStatusResponse$statusReason name as making an account Pending ("member accounts of an organization require more time to be enrolled in the service") is in flight in the same store.
