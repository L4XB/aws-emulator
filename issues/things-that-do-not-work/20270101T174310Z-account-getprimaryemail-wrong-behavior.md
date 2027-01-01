Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 1ca156c3b15892f83745ecc78dbbd2c0825372a6

# GetPrimaryEmail's header declares AccountId required, while the model calls it optional and the handler implements the absent-member path

_Filed: 2027-01-01T17:43:09Z_
_Operation: GetPrimaryEmail | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ca156c3b15892f83745ecc78dbbd2c0825372a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler file's "Modeled contract" Input census marks `AccountId` **required**. The model declares no `@required` on that member, and the member's own documentation states the opposite in two sentences — "The `AccountId` is optional. If you omit it, the operation returns the primary email address of the calling account. Omitting `AccountId` is supported when the caller is the management account of an organization that has multi-party approval enabled." That second sentence is the rule this very handler exists to enforce: it resolves the target through `protected_target_account_id`, whose whole purpose is deciding what an ABSENT `AccountId` means. A header that says the member must be present describes an operation in which that code path is unreachable.

## Evidence

services/service-com-amazonaws-account-account/src/ops/get_primary_email.rs:60 — `//! * `AccountId` (AccountId, pattern ^\d{12}$) **required** — Specifies the 12-digit account`

Model (`smithy_query(query="doc", shape="GetPrimaryEmailRequest", member="AccountId")`): "<p>The <code>AccountId</code> is optional. If you omit it, the operation returns the primary email address of the calling account. Omitting <code>AccountId</code> is supported when the caller is the management account of an organization that has multi-party approval enabled.</p>" — and OPERATIONS.md:138 renders the member as `- **Input:** `AccountId` (string, pattern ^\d{12}$)` with no `required` marker.

The same file contradicts its own header:
- get_primary_email.rs:177-182 — `// `AccountId` documentation states that the management account can't` / `// specify its own `AccountId`. The member is OPTIONAL, and left out the` / `// call "returns the primary email address of the calling account"`
- get_primary_email.rs:189-191 — `let account_id = store` / `.protected_target_account_id(input.account_id.as_deref(), now)`

Test coverage: `tests/all/primary_email_read.rs` and `tests/all/own_account_target_refusal.rs` drive both the named-account and the absent-member paths over HTTP; no test asserts the header census.

## Steps to Reproduce

1. Run smithy_query(query="doc", shape="GetPrimaryEmailRequest", member="AccountId") and read the sentence "The AccountId is optional."
2. Read services/service-com-amazonaws-account-account/src/ops/get_primary_email.rs line 60 and observe the member marked **required**
3. Read lines 174-194 of the same file and observe the handler calling the member OPTIONAL and passing `input.account_id.as_deref()` into `protected_target_account_id`
