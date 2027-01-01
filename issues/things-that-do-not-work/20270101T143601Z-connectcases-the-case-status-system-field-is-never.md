Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectcases.merge-case-into-itself-rejected connectcases.merge-cases-moves-comment-and-closes-secondary
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases.merge-case-into-itself-rejected|run#19|AssertionError|assert still == "open", f"the refused merge left the case with status {still!r}, expected 'open'"
Issue-Key: connectcases.merge-cases-moves-comment-and-closes-secondary|run#36|AssertionError|assert state == "closed", f"the secondary case's status is {state!r} after the merge"
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: 076669ab0899bb1a1ece0879f01038e3cdbce7aa

# connectcases: the case `status` system field is never initialised to "open" on create and a merge closes the secondary case with "Closed" instead of "closed"

> _Note: this issue was identified against the code base at commit `076669ab0899bb1a1ece0879f01038e3cdbce7aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCase, CreateCase, StartMergeCases

## Description
Three net-new root causes in the Amazon Connect Cases emulator, all in how the reserved `status` system field of a case is written and worded. They are independent fixes in different components (the CreateCase handler's field defaulting, the merge-completion constant in state, and the merge refusal wording) and must each be closed before the two failing checks pass.

Cause 1 of 3 — CreateCase never writes the system `status` field, so a freshly created case reports no status at all.
AWS: Smithy: CreateCase input `status` -> CaseStatus @length 1..100, pattern ^[a-zA-Z0-9_\-\s]+$, documented "The status of the case. You can set the status here or as the `status` field in `fields`, but not both" — it is OPTIONAL, and the model declares no enum of values, so the value set is recorded behavior only. The recorded behavior of Cases is that every case exists in a lifecycle state: a case created without a `status` parameter and without a `status` entry in `fields` is created OPEN, and GetCase(domainId, caseId, fields=[{id:'status'}]) answers HTTP 200 with exactly one FieldValue whose id is `status` and whose value is {"stringValue": "open"} — lowercase, and `open` is fixed text, not a per-run value.
Emulator: GetCase for that case returns NO entry for `status` at all (the `fields` list comes back without it), so a client reading the case's status gets nothing. Confirmed in the source: services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/create_case.rs stores only the field values the request carried (the `field_values` map built at the `stored = domain.cases.entry(...)` insert, around lines 409-430) and adds no default for `status`; services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/get_case.rs then filters the requested ids through `case.field_values.get(requested)` (around lines 264-279), so an id the case holds no value for is simply omitted.
Why: a client that reads a case's status to decide whether it may act on it (close it, merge it, route it) gets an absent field where AWS always gives it `open`, and has no way to tell "newly created" from "field does not exist". It also makes the emulator's own closed-case logic dead on arrival: `Case::is_closed` in src/state/merges.rs reads the same field, so before any write every case reads as not-closed by accident rather than because it is open, and a reopened/never-set case and an open case are indistinguishable.
Fix: the CreateCase handler's system-field defaulting — a create that provides no value for `status` (neither via the top-level `status` parameter nor via a `fields` entry) must store `status` = stringValue "open" in the case's field values, so every read of the case reports it. The same default must hold for the other case-creating paths that write a case's initial field values.
Traces: connectcases.merge-case-into-itself-rejected (`AssertionError: the refused merge left the case with status None, expected 'open'` — GetCase(fields=[{id:'status'}]) on a case created moments earlier returned no status value).

Cause 2 of 3 — a completed merge closes the secondary case with the status value "Closed" instead of AWS's "closed".
AWS: Smithy: StartMergeCases documents that when the merge finishes "the secondary case is closed"; CaseStatus is an unconstrained string (@length 1..100, pattern ^[a-zA-Z0-9_\-\s]+$) with no modeled enum, so the exact token is recorded behavior only: the Cases `status` system field reads back `closed`, all lowercase, as fixed text. After GetMergeCasesStatus reports COMPLETED for the secondary case, GetCase(domainId, secondaryCaseId, fields=[{id:'status'}]) answers one FieldValue `{id:'status', value:{stringValue:'closed'}}`.
Emulator: the same read answers `{id:'status', value:{stringValue:'Closed'}}` — capital C. Confirmed in the source: services/service-com-amazonaws-connectcases-amazonconnectcases/src/state/merges.rs declares `pub const CASE_STATUS_CLOSED: &str = "Closed";` (line 90) and `complete_merge` inserts `FieldValueUnion::stringValue(CASE_STATUS_CLOSED.to_string())` into the secondary case's field values (lines 397-401).
Why: the status value is data a client compares, filters and branches on. Any consumer that tests `status == "closed"` (the value AWS returns), filters cases with a FieldFilter equalTo "closed", or renders the status verbatim sees a case that AWS calls closed as neither open nor closed against the emulator — closed cases silently drop out of "closed" queries and stay in "open" ones. Note the emulator's own `Case::is_closed` compares case-insensitively, so internally it still behaves, which is exactly why the wrong token escapes only to clients.
Fix: the merge-completion state (the CASE_STATUS_CLOSED constant in src/state/merges.rs, and anything else that writes a terminal status) must write the lowercase token AWS writes. Pair it with Cause 1 so `open`/`closed` are the one vocabulary the field uses.
Traces: connectcases.merge-cases-moves-comment-and-closes-secondary (`AssertionError: the secondary case's status is 'Closed' after the merge`).

Cause 3 of 3 — StartMergeCases against an already-closed case is refused with the emulator's own wording, not AWS's.
AWS: Smithy: StartMergeCases -> ValidationException (client, httpError 400); the documented rule is that the request fails with a ValidationException and no merge starts if "either case is closed". The recorded message for that class is `Cannot merge a closed case. Case ID: <caseId>` — `Cannot merge a closed case. Case ID: ` is fixed text and the trailing value is the id of the closed case taken from the request (the secondary case id in the failing check), appended bare with no quoting.
Emulator: src/state/merges.rs `merge_of_a_closed_case` (lines 548-552) builds `Case '<caseId>' is closed and cannot take part in a merge.` — right error code and status, wrong message: different fixed text, and the id is single-quoted where AWS does not quote it.
Why: callers surface the service's message to operators and some match on it; a message that differs from AWS's wording makes the emulator's refusal unrecognisable and breaks any log/alarm pattern keyed to it.
Fix: the StartMergeCases refusal wording in src/state/merges.rs — `merge_of_a_closed_case` must emit AWS's sentence with the closed case's id substituted.
Traces: connectcases.merge-cases-moves-comment-and-closes-secondary. This check's FINAL assertion is the one that carries this cause; the run currently stops earlier, at the status comparison of Cause 2, so the wrong wording is not in today's replay output but is read straight off the handler. A fixer that closes Causes 1 and 2 only will see this check fail again on this assertion.

Not covered by an existing issue: the open issue 20261231T213129Z-connectcases-case-event-configuration-and-getcase-responses-omit.md also concerns GetCase, but its GetCase cause is the missing FieldValue.name member, not the absent/miswritten `status` VALUE described here; 20261231T213129Z-connectcases-request-body-and-field-bound-validation-missing.md concerns requests wrongly accepted with 200 and names none of these.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 31/41 checks passed; these are the only two failing checks not already owned by an open issue.

Cause 1 — connectcases.merge-case-into-itself-rejected
  Expected: GetCase(domainId, caseId, fields=[{'id':'status'}]) on a case created seconds earlier returns fields containing exactly one entry {'id':'status','value':{'stringValue':'open'}}.
  Actual:   the entry is absent; the check's extraction yields None.
  Assertion: "AssertionError: the refused merge left the case with status None, expected 'open'"
  (Everything the check asserts before this passed: the self-merge is refused with ValidationException 'Primary case ID and secondary case ID must be different.' and GetMergeCasesStatus answers ResourceNotFoundException 'No ongoing merge exists for case <caseId>'. The same check asserts again, after a successful merge of the other case, that the PRIMARY case still reads 'open' — that assertion also needs this default.)

Cause 2 — connectcases.merge-cases-moves-comment-and-closes-secondary
  Setup: two cases in one domain, a Comment related item on the secondary, StartMergeCases(caseId=primary, secondaryCaseIds=[secondary], relatedItemsConfiguration={'comment': True}); GetMergeCasesStatus(secondary) reaches 'COMPLETED' and names the right primary/secondary, and the primary's GetMergeCasesStatus 404 wording matched.
  Expected: GetCase(domainId, secondary, fields=[{'id':'status'}]) -> stringValue 'closed'.
  Actual:   stringValue 'Closed'.
  Assertion: "AssertionError: the secondary case's status is 'Closed' after the merge" (the check re-polls for up to 90 s, so this is the settled value, not a race).
  Source: src/state/merges.rs:90 `pub const CASE_STATUS_CLOSED: &str = "Closed";`, written into the secondary case at src/state/merges.rs:397-401.

Cause 3 — connectcases.merge-cases-moves-comment-and-closes-secondary (final assertion, not reached this run)
  Expected: StartMergeCases(caseId=primary, secondaryCaseIds=[secondary]) after the merge completed -> ('ValidationException', 'Cannot merge a closed case. Case ID: <secondaryCaseId>').
  Actual (from src/state/merges.rs:548-552): ('ValidationException', "Case '<secondaryCaseId>' is closed and cannot take part in a merge.").
  Fixed text vs values: 'Cannot merge a closed case. Case ID: ' is fixed; the id is the secondary case id from the request.

## Steps to Reproduce
Common setup (as both checks do): CreateDomain(name=<unique>), poll GetDomain until domainStatus is 'Active', CreateTemplate(domainId, name=<unique>, status='Active').

Cause 1: CreateCase(domainId, templateId, fields=[{'id':'title','value':{'stringValue':'<any title>'}}]) — provide no `status` parameter and no `status` field entry. Then call GetCase(domainId, caseId, fields=[{'id':'status'}]). AWS returns one field {'id':'status','value':{'stringValue':'open'}}; the emulator returns a `fields` list with no 'status' entry.

Cause 2: create two cases as above (primary, secondary) and a Comment related item on the secondary via CreateRelatedItem(type='Comment', content={'comment':{'body':'<text>','contentType':'Text/Plain'}}). Call StartMergeCases(domainId, caseId=primary, secondaryCaseIds=[secondary], relatedItemsConfiguration={'comment': True}) and poll GetMergeCasesStatus(domainId, caseId=secondary) until status == 'COMPLETED'. Then GetCase(domainId, caseId=secondary, fields=[{'id':'status'}]): AWS gives stringValue 'closed', the emulator gives 'Closed'.

Cause 3: continuing from Cause 2's completed merge, call StartMergeCases(domainId, caseId=primary, secondaryCaseIds=[secondary]) again and read the error: AWS answers HTTP 400 ValidationException with message 'Cannot merge a closed case. Case ID: <secondary>'; the emulator answers HTTP 400 ValidationException with "Case '<secondary>' is closed and cannot take part in a merge."

(Any case in any domain reproduces Cause 1; no account-specific value, clock value or request id is involved in any of the three.)
