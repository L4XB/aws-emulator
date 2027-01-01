Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 1ca156c3b15892f83745ecc78dbbd2c0825372a6

# AcceptPrimaryEmailUpdate's modeled-contract header is stale: AccountId marked required, RequesterComment and MpaSessionArn absent, and the summary knows nothing of the approval path

_Filed: 2027-01-01T17:43:09Z_
_Operation: AcceptPrimaryEmailUpdate | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ca156c3b15892f83745ecc78dbbd2c0825372a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler file's own "Modeled contract for `AcceptPrimaryEmailUpdate`" census and its hand-written summary both describe a different operation than the one the model declares and the one the code below them implements, in four ways:

1. `AccountId` is listed **required**. The model does not mark it `@required`, and the member's own documentation says "The `AccountId` is optional." The handler itself types it `Option<String>` and implements the absent-member path through `protected_target_account_id`, whose comment says the opposite of the header.
2. `RequesterComment` is absent from the Input census entirely, although the model declares it on this operation (and the sibling MPA handlers DO list their own `RequesterComment`). That omission is why the member is dropped on the wire — the separate open issue `20261227T173420Z-account-acceptprimaryemailupdate-parameter-ignored--r2` is about exactly the member this census never mentions.
3. `MpaSessionArn` is absent from the Output census, although the model declares it and the handler returns it.
4. The summary states flatly that "An accepted update is `ACCEPTED`" and that the call acts on "the MEMBER account the request names" — while the handler, on an account the organization protects, makes the update `PENDING_APPROVAL` with an approval session, and serves a call that names no account at all.

The header is the first thing a reader of this operation consults; as written it under-reports the input surface, the output surface and the state machine the file implements.

## Evidence

services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs:66 — `//! * `AccountId` (AccountId, pattern ^\d{12}$) **required** — Specifies the 12-digit account`

Model (`smithy_query(query="operation", operation="AcceptPrimaryEmailUpdate")`): `"input": {"AccountId": {"target": "AccountId", "pattern": "^\\d{12}$"}, "PrimaryEmail": {... "required": true ...}, "Otp": {... "required": true ...}, "RequesterComment": {"target": "RequesterComment", "length": {"max": 200}, "sensitive": true}}` and `"output": {"Status": "PrimaryEmailUpdateStatus", "MpaSessionArn": {...}}` — no `required` on `AccountId`; `RequesterComment` and `MpaSessionArn` both present.

`smithy_query(query="doc", shape="AcceptPrimaryEmailUpdateRequest", member="AccountId")`: "<p>The <code>AccountId</code> is optional. If you omit it, the operation applies to the calling account. Omitting <code>AccountId</code> is supported when the caller is the management account of an organization that has multi-party approval enabled.</p>"

The same file contradicts its own header:
- accept_primary_email_update.rs:204 — `// OPTIONAL, and left out the call "applies to the calling account",` (the handler comment)
- accept_primary_email_update.rs:219 — `let account_id = match store.protected_target_account_id(input.account_id.as_deref(), now) {`
- accept_primary_email_update.rs:353 — `update.accept_pending_approval(session_arn.clone(), now);`
- accept_primary_email_update.rs:365 — `mpa_session_arn,`

Header Input census, lines 64-79, lists only `AccountId`, `Otp`, `PrimaryEmail`; Output census, lines 81-84, lists only `Status`.

Summary contradicted by the code: accept_primary_email_update.rs:5 `//! the MEMBER account the request names:` and :9 `//! accepted update is `ACCEPTED`, and its`.

For contrast, the siblings do carry their comment/session members: put_mpa_configuration.rs:72 `//! * `RequesterComment` (RequesterComment, len ..200) — An optional comment, up to 200` and delete_mpa_configuration.rs:63 `//! * `MpaSessionArn` (MpaSessionArn, len 20..2048, pattern`.

Test coverage: `tests/all/primary_email_update_acceptance.rs` drives the acceptance (including the passcode refusals); no test asserts the header census.

## Steps to Reproduce

1. Run smithy_query(query="operation", operation="AcceptPrimaryEmailUpdate") and note that AccountId carries no `required`, that the input carries RequesterComment, and that the output carries MpaSessionArn
2. Read services/service-com-amazonaws-account-account/src/ops/accept_primary_email_update.rs lines 61-85 and observe AccountId marked **required**, no RequesterComment in the Input list and no MpaSessionArn in the Output list
3. Read lines 204 and 219 of the same file and observe the handler's own comment calling the member OPTIONAL and passing `input.account_id.as_deref()` into `protected_target_account_id`
4. Read lines 340-366 and observe the PENDING_APPROVAL acceptance path and the `mpa_session_arn` the output carries, neither of which the summary at lines 4-12 mentions
