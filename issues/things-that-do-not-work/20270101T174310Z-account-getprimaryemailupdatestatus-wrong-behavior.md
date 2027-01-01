Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 1ca156c3b15892f83745ecc78dbbd2c0825372a6

# GetPrimaryEmailUpdateStatus's Output census omits MpaStatus, the member the handler two hundred lines below it returns

_Filed: 2027-01-01T17:43:09Z_
_Operation: GetPrimaryEmailUpdateStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ca156c3b15892f83745ecc78dbbd2c0825372a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler file's "Modeled contract" Output census lists only `Status` and `UpdatedAt`. The model declares a third output member, `MpaStatus` (`PrimaryEmailMpaStatus`), documented as "The approval session for the primary email update, with its Amazon Resource Name (ARN) and status. This member is present only when the update required multi-party approval" — and the handler computes and returns exactly that member. So the file's own statement of what this operation answers is missing one third of the response, in the very operation whose other statement (the handler comment at line 209) quotes the `MpaStatus` documentation verbatim.

## Evidence

Model (`smithy_query(query="shape", shape="GetPrimaryEmailUpdateStatusResponse")`): `"MpaStatus": {"target": "PrimaryEmailMpaStatus", "doc": "<p>The approval session for the primary email update, with its Amazon Resource Name (ARN) and status. This member is present only when the update required multi-party approval.</p>"}`

services/service-com-amazonaws-account-account/src/ops/get_primary_email_update_status.rs:66-72 — the whole Output census:
```
//! ## Output
//!
//! * `Status` (PrimaryEmailUpdateStatus, one of: ACCEPTED | COMPLETED | FAILED | PENDING |
//!   PENDING_APPROVAL) **required** — The status of the most recent primary email update
//!   request.
//! * `UpdatedAt` (Timestamp) — The date and time that the most recent primary email update
//!   status was last changed.
```

The same file returns the omitted member:
- get_primary_email_update_status.rs:209 — `// "Present only when the update required multi-party approval": the`
- get_primary_email_update_status.rs:212 — `mpa_status: update.settled_mpa_status(now),`

And the generated type carries it: src/ops/types/get_primary_email_update_status_types.rs:25 — `pub mpa_status: Option<PrimaryEmailMpaStatus>,`

Test coverage: `tests/all/primary_email_update.rs` and `tests/all/primary_email_update_acceptance.rs` drive the status read; no test asserts the header census.

## Steps to Reproduce

1. Run smithy_query(query="shape", shape="GetPrimaryEmailUpdateStatusResponse") and note the three members Status, UpdatedAt and MpaStatus
2. Read services/service-com-amazonaws-account-account/src/ops/get_primary_email_update_status.rs lines 66-72 and observe only Status and UpdatedAt are listed
3. Read lines 204-213 of the same file and observe `mpa_status: update.settled_mpa_status(now)` in the answer the handler builds
