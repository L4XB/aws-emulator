Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: account.alternate-contact-unknown-type-denied account.region-opt-status-invalid-region-name-denied account.list-regions-status-filter-case-sensitive-rejected account.website-url-over-256-rejected-contact-unchanged account.list-regions-status-filters-partition-catalog
Issue-Shape-Id: com.amazonaws.account#Account
Issue-Key: account.alternate-contact-unknown-type-denied|run#4|AssertionError|assert got == expected, f"{op} with type {_UNKNOWN_TYPE!r} was refused with {got!r}"
Issue-Key: account.region-opt-status-invalid-region-name-denied|run#9|AssertionError|assert got == expected, f"a 51-character Region name was refused with {got!r}"
Issue-Key: account.list-regions-status-filter-case-sensitive-rejected|run#6|AssertionError|assert message == _not_in_enum(bad), f"filter {statuses!r} was refused with {message!r}"
Issue-Key: account.website-url-over-256-rejected-contact-unchanged|run#12|AssertionError|assert got == want, f"a 257-character WebsiteUrl was refused as {got!r}, expected {want!r}"
Issue-Key: account.list-regions-status-filters-partition-catalog|run#9|AssertionError|assert _names(empty_filter) == catalog, (
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Trace-Services: com.amazonaws.account#Account
Issue-Commit: 2de79975b426de8e504ffa1585d2ea6282e1c02f

# account: 5 net-new causes — invalid AlternateContactType and invalid RegionName are refused 400 ValidationException instead of 403 AccessDeniedException, two validation messages use the wrong wording family, and an empty RegionOptStatusContains filter lists no Regions

> _Note: this issue was identified against the code base at commit `2de79975b426de8e504ffa1585d2ea6282e1c02f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAlternateContact, PutAlternateContact, DeleteAlternateContact, GetRegionOptStatus, ListRegions, PutContactInformation

## Description
Five distinct root causes in the `account` service, all grounded in failing behavioral checks. The service answers (26/31 of its checks pass), so these are fidelity defects, not a bootstrap gap.

=== Cause 1 of 5: an AlternateContactType outside the enum is refused as a request-validation error instead of an authorization refusal ===
AWS: for GetAlternateContact, PutAlternateContact and DeleteAlternateContact, a value of AlternateContactType outside the modeled set is refused at AUTHORIZATION, not at the request boundary: HTTP 403, Error.Code `AccessDeniedException`, Error.Message `User: <caller-arn> is not authorized to perform: account:<OperationName> (You specified an invalid Alternate Contact type.)`. Fixed text of that message: `User: `, ` is not authorized to perform: account:`, ` (You specified an invalid Alternate Contact type.)`. Variable parts: the caller ARN (from the signing identity, i.e. what STS GetCallerIdentity reports for the caller) and the operation name (`GetAlternateContact` / `PutAlternateContact` / `DeleteAlternateContact`) of the call being refused. Smithy: GetAlternateContact/PutAlternateContact/DeleteAlternateContact.AlternateContactType targets com.amazonaws.account#AlternateContactType, values [BILLING, OPERATIONS, SECURITY]; all three model AccessDeniedException (httpError 403) alongside ValidationException (httpError 400). The model cannot express WHICH of the two an out-of-set value takes; the recording shows AWS takes the 403 one.
Emulator: the generated request-boundary enum walk refuses first with HTTP 400 `ValidationException` and the framework message `1 validation error detected: Value 'MARKETING' at 'alternateContactType' failed to satisfy constraint: Member must satisfy enum value set: [BILLING, OPERATIONS, SECURITY]`, so the handler's own contact-type rule is never reached and no authorization refusal is ever produced.
Why: a client that distinguishes "I am not allowed to touch this contact type" (403, retry/escalate as a permissions problem) from "my request was malformed" (400, never retried) is told the wrong thing, and any client matching on the AccessDeniedException code or on the `(You specified an invalid Alternate Contact type.)` suffix never matches. Error-handling branches keyed on 403 vs 400 take the wrong path for every unlisted contact type.
Fix: belongs in the three alternate-contact handlers' validation ordering — the out-of-set contact-type value must reach the handler (or an account-level pre-check) and be answered as the modeled AccessDeniedException with AWS's message, rather than being pre-empted by the generic enum boundary walk. Related but NOT the same work item: open issue `20261229T110953Z-account-getalternatecontact-error-response--r2.md` describes the static precedence inversion in these three handlers and explicitly records that the boundary enum walk pre-empts `state::alternate_contact_type_target`, making it unreachable; it does not report this wire divergence (wrong status, code and message) and does not carry this check's replay key.
Traces: check `account.alternate-contact-unknown-type-denied`. Handlers: services/service-com-amazonaws-account-account/src/ops/get_alternate_contact.rs, .../delete_alternate_contact.rs, .../put_alternate_contact.rs; rule at .../src/state.rs (`alternate_contact_type_target`).

=== Cause 2 of 5: an out-of-bounds or empty RegionName on GetRegionOptStatus is refused as a request-validation error instead of an authorization refusal ===
AWS: GetRegionOptStatus refuses a RegionName past the 50-character bound, and an empty RegionName, at AUTHORIZATION: HTTP 403, Error.Code `AccessDeniedException`, Error.Message `User: <caller-arn> is not authorized to perform: account:GetRegionOptStatus (You specified an invalid target region.)`. Fixed text: `User: `, ` is not authorized to perform: account:GetRegionOptStatus (You specified an invalid target region.)`; the only variable part is the caller ARN. Smithy: GetRegionOptStatusRequest.RegionName is @required with @length(min:1,max:50); the operation models both AccessDeniedException (403) and ValidationException (400), and the recording shows the 403 one is taken for a name the service cannot resolve to a Region.
Emulator: HTTP 400 `ValidationException` with the message `[string "<name>" is too long (length: 51, maximum allowed: 50)]` for the over-bound name (the recorded instance was a 51-character name), i.e. the length constraint is enforced at the boundary and the authorization refusal is never produced. The empty-name leg was not reached because the over-bound leg already diverged.
Why: same class of harm as Cause 1 — a caller probing an unknown/mistyped Region gets a 400 "your request is malformed" where AWS reports a 403 permissions refusal naming the invalid target Region, so permission-vs-input error branches diverge and nothing matches on AccessDeniedException.
Fix: belongs in GetRegionOptStatus's validation ordering/handler — an unresolvable RegionName (over-bound or empty) must be answered as the modeled AccessDeniedException with the `(You specified an invalid target region.)` message rather than refused by the generic length walk.
Traces: check `account.region-opt-status-invalid-region-name-denied`. Handler: services/service-com-amazonaws-account-account/src/ops/get_region_opt_status.rs; rule at .../src/state.rs (`region_opt_target`).

=== Cause 3 of 5: the ListRegions RegionOptStatusContains enum refusal uses the wrong message wording ===
AWS: a lower- or mixed-case status in RegionOptStatusContains is refused with HTTP 400 and Error.Code `ValidationException` (both of which the emulator gets right), and Error.Message in the JSON-schema wording: `[instance value ("<value>") not found in enum (possible values: ["ENABLED","ENABLING","DISABLING","DISABLED","ENABLED_BY_DEFAULT"])]`. Fixed text: the `[instance value ("`, `") not found in enum (possible values: `, `)]` scaffolding and the quoted, comma-separated value list of com.amazonaws.account#RegionOptStatus; the only variable part is the offending value copied from the request. Smithy: RegionOptStatusList member targets RegionOptStatus, values [ENABLED, ENABLING, DISABLING, DISABLED, ENABLED_BY_DEFAULT]; matching is case-sensitive.
Emulator: HTTP 400 ValidationException with the other wording family — `1 validation error detected: Value 'enabled_by_default' at 'regionOptStatusContains.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, ENABLING, DISABLING, DISABLED, ENABLED_BY_DEFAULT]`.
Why: the error message is part of the contract. A client (or a test fixture, or a log-scraping operator) that parses the offending value out of AWS's `instance value ("...")` form, or that asserts the message text, sees a message AWS never emits; the emulator also leaks a wire-path index (`regionOptStatusContains.1.member`) AWS does not report here.
Fix: belongs in the account service's input-validation message rendering for enum members (the wording family this service uses), not in ListRegions' business logic.
Traces: check `account.list-regions-status-filter-case-sensitive-rejected`. Validation/serialization path for services/service-com-amazonaws-account-account/src/ops/list_regions.rs.

=== Cause 4 of 5: the PutContactInformation WebsiteUrl length refusal uses the wrong message wording ===
AWS: a WebsiteUrl past the 256-character bound is refused with HTTP 400, Error.Code `ValidationException`, and Error.Message in the same JSON-schema wording: `[string "<value>" is too long (length: <actual>, maximum allowed: 256)]`. Fixed text: `[string "`, `" is too long (length: `, `, maximum allowed: `, `)]`; variable parts are the submitted URL, its actual character count, and the member's modeled maximum. Smithy: ContactInformation.WebsiteUrl @length(min:1,max:256). Note the emulator already produces this family for other members of the same request — the sibling assertion in the same check, that a 256-character WebsiteUrl beside a malformed PhoneNumber is refused with `[ECMA 262 regex "^[+][\s0-9()-]+$" does not match input string "<phone>"]`, PASSED — so the service renders pattern refusals in AWS's wording and length refusals in the other one.
Emulator: HTTP 400 ValidationException with `1 validation error detected: Value at 'contactInformation.websiteUrl' failed to satisfy constraint: Member must have length less than or equal to 256`.
Why: same as Cause 3 — a client asserting on or parsing the refusal message gets text AWS never emits, and the message no longer reports the offending value or its actual length, which AWS's form does. Hypothesis: the length rule for members of a nested structure is rendered by the generic framework validator while the pattern rule is rendered by this service's own wording, which is why one leg of the same request is right and the other wrong.
Fix: belongs in the account service's input-validation message rendering for @length constraints (including members of nested structures such as ContactInformation). The stored-contact half of the check (GetContactInformation unchanged across refused writes) was not reached and is not asserted here.
Traces: check `account.website-url-over-256-rejected-contact-unchanged`. Validation path for services/service-com-amazonaws-account-account/src/ops/put_contact_information.rs and `state::validated_contact_information`.

=== Cause 5 of 5: an EMPTY RegionOptStatusContains list filters out every Region instead of filtering nothing ===
AWS: ListRegions with `RegionOptStatusContains=[]` returns the whole Region catalog — the same listing as a call with no filter at all (recorded behavior only; the model states only that "passing in a value of ENABLING will only return a list of Regions with a Region status of ENABLING" and says nothing about an empty list, and the recording shows the empty list behaving as "no filter").
Emulator: the empty filter matches NOTHING — the check's unfiltered listing and empty-filter listing differ by the entire catalog it had just read (34 Region names in the recorded run, i.e. every Region the unfiltered call reported), consistent with the empty-filter call returning no Regions at all. The cause is visible in the handler: services/service-com-amazonaws-account-account/src/ops/list_regions.rs:288-290 filters with `wanted.is_none_or(|statuses| statuses.iter().any(|value| value == status))`, so an ABSENT filter matches every Region while a PRESENT-but-EMPTY one matches none (`any` over an empty slice is false). The handler's own comment at :265-272 only covers the absent case.
Why: a client that builds its status filter from a (possibly empty) user selection, or that normalizes "no statuses selected" to an empty list rather than omitting the member, sees an empty Region catalog against the emulator and the full catalog against AWS — a silent wrong answer with a 200 status, not an error. Downstream logic that concludes "this account has no Regions" from that page acts on data AWS would never return. The same check's all-status-filter, per-status-partition and disjointness assertions were never reached, so they are not asserted here.
Fix: belongs in the ListRegions handler's filter predicate — an empty RegionOptStatusContains must be treated as no filter.
Traces: check `account.list-regions-status-filters-partition-catalog`; services/service-com-amazonaws-account-account/src/ops/list_regions.rs:273-292.

## Evidence
Behavioral suite: account 26/31 (84%), 5 failed. None of the five failures is marked ALREADY FILED or OWNED.

Cause 1 — check `account.alternate-contact-unknown-type-denied`:
  expected: ('AccessDeniedException', "User: <caller-arn> is not authorized to perform: account:DeleteAlternateContact (You specified an invalid Alternate Contact type.)")  [HTTP 403]
  actual:   ('ValidationException', "1 validation error detected: Value 'MARKETING' at 'alternateContactType' failed to satisfy constraint: Member must satisfy enum value set: [BILLING, OPERATIONS, SECURITY]")  [HTTP 400]
  AssertionError: "DeleteAlternateContact with type 'MARKETING' was refused with (...)". The same expectation applies to GetAlternateContact and PutAlternateContact; the SECURITY read that precedes it passed.

Cause 2 — check `account.region-opt-status-invalid-region-name-denied`:
  expected: ('AccessDeniedException', "User: <caller-arn> is not authorized to perform: account:GetRegionOptStatus (You specified an invalid target region.)")  [HTTP 403]
  actual:   ('ValidationException', '[string "<51-character region name>" is too long (length: 51, maximum allowed: 50)]')  [HTTP 400]
  AssertionError: "a 51-character Region name was refused with (...)". The caller's own-Region read that precedes it passed; the empty-name leg was not reached.

Cause 3 — check `account.list-regions-status-filter-case-sensitive-rejected`:
  HTTP 400 and code ValidationException matched; the message diverged.
  expected: '[instance value ("enabled_by_default") not found in enum (possible values: ["ENABLED","ENABLING","DISABLING","DISABLED","ENABLED_BY_DEFAULT"])]'
  actual:   "1 validation error detected: Value 'enabled_by_default' at 'regionOptStatusContains.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, ENABLING, DISABLING, DISABLED, ENABLED_BY_DEFAULT]"

Cause 4 — check `account.website-url-over-256-rejected-contact-unchanged`:
  expected: ('ValidationException', '[string "<257-character url>" is too long (length: 257, maximum allowed: 256)]')
  actual:   ('ValidationException', "1 validation error detected: Value at 'contactInformation.websiteUrl' failed to satisfy constraint: Member must have length less than or equal to 256")
  The preceding assertion in the same check — a 256-character WebsiteUrl beside PhoneNumber "+1 front desk" refused as ('ValidationException', '[ECMA 262 regex "^[+][\\s0-9()-]+$" does not match input string "+1 front desk"]') — PASSED, which is the evidence that the pattern wording is right and the length wording is not.

Cause 5 — check `account.list-regions-status-filters-partition-catalog`:
  AssertionError: "an empty status filter listed ['af-south-1', 'ap-east-1', ..., 'us-west-2'] differently from no filter" — the printed set is the symmetric difference between the empty-filter listing and the unfiltered catalog, and it is the whole catalog the unfiltered call had just returned, so the empty filter matched no Region. The preceding assertions (catalog has no duplicate, contains the caller's Region, reports only modeled statuses) all passed.
  Code: src/ops/list_regions.rs:288-290 `wanted.is_none_or(|statuses| statuses.iter().any(|value| value == status))`.

Smithy (services/service-com-amazonaws-account-account/smithy-model/com-amazonaws-account-account.json): AlternateContactType values [BILLING, OPERATIONS, SECURITY]; RegionOptStatus values [ENABLED, ENABLING, DISABLING, DISABLED, ENABLED_BY_DEFAULT]; GetRegionOptStatusRequest.RegionName @required @length(1,50); ContactInformation.WebsiteUrl @length(1,256), ContactInformation.PhoneNumber @pattern("^[+][\\s0-9()-]+$"); all five operations model AccessDeniedException (403) and ValidationException (400); ListRegionsRequest.RegionOptStatusContains documents only the "passing in a value of ENABLING will only return ENABLING Regions" filtering rule.

## Steps to Reproduce
Prerequisite: the emulator is up and the `account` service is bootstrapped (it answers — 26/31 of its checks pass).

Cause 1: call DeleteAlternateContact (and GetAlternateContact, and PutAlternateContact with Name/Title/EmailAddress/PhoneNumber) with AlternateContactType="MARKETING" — a value outside [BILLING, OPERATIONS, SECURITY]. Observe HTTP 400 ValidationException with the enum-set message; AWS answers HTTP 403 AccessDeniedException "User: <caller-arn> is not authorized to perform: account:<Op> (You specified an invalid Alternate Contact type.)". Replay check `account.alternate-contact-unknown-type-denied`.

Cause 2: call GetRegionOptStatus with a 51-character RegionName (e.g. "zz-example-" + "q"*40), and again with RegionName="" using a botocore client configured with parameter_validation=False. Observe HTTP 400 ValidationException with the length message; AWS answers HTTP 403 AccessDeniedException "... account:GetRegionOptStatus (You specified an invalid target region.)". Replay check `account.region-opt-status-invalid-region-name-denied`.

Cause 3: call ListRegions with RegionOptStatusContains=["enabled_by_default"], and again with ["ENABLED", "Enabled_By_Default"]. Status 400 and code ValidationException are right; compare the message against AWS's '[instance value ("<value>") not found in enum (possible values: ["ENABLED","ENABLING","DISABLING","DISABLED","ENABLED_BY_DEFAULT"])]'. Replay check `account.list-regions-status-filter-case-sensitive-rejected`.

Cause 4: call PutContactInformation with a complete contact whose WebsiteUrl is 257 characters. Compare the message against AWS's '[string "<value>" is too long (length: 257, maximum allowed: 256)]'. Contrast with the same request carrying a 256-character WebsiteUrl and PhoneNumber="+1 front desk", which is already refused in AWS's wording. Replay check `account.website-url-over-256-rejected-contact-unchanged`.

Cause 5: call ListRegions with no RegionOptStatusContains and collect every page, then call it again with RegionOptStatusContains=[] and collect every page. The first returns the Region catalog, the second returns no Regions; AWS returns the identical catalog for both. Replay check `account.list-regions-status-filters-partition-catalog`.
