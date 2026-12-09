Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mpa.delete-inactive-approval-team-version-session-arn-rejected mpa.list-sessions-unknown-team-in-own-account-not-found mpa.start-approval-team-baseline-unknown-own-team-rejected
Issue-Shape-Id: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Key: mpa.delete-inactive-approval-team-version-session-arn-rejected|run#13|AssertionError|assert PATTERN_ERROR.fullmatch(message or ""), f"a session-ARN delete answered {message!r}"
Issue-Key: mpa.list-sessions-unknown-team-in-own-account-not-found|run#15|AssertionError|assert got == ("ValidationException", MALFORMED.format(value=bad_arn)), (
Issue-Key: mpa.start-approval-team-baseline-unknown-own-team-rejected|run#10|AssertionError|assert bare == ("ResourceNotFoundException", REQUIRED_MISSING, 404), (
Issue-Commit: b7dfcdb0cd846cd5f8593568280ad5b1be7896e9

# mpa: 2 net-new causes — malformed approval-team ARNs on DeleteInactiveApprovalTeamVersion/ListSessions are refused with the service's 'Invalid Resource Arn' sentence instead of AWS's constraint-violation report, and StartApprovalTeamBaseline's 404 for an unknown team carries the generic not-found sentence

> _Note: this issue was identified against the code base at commit `b7dfcdb0cd846cd5f8593568280ad5b1be7896e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteInactiveApprovalTeamVersion

## Description
Two net-new root causes in the mpa crate, both message-text divergences on refusals whose status and error code are already correct.

Cause 1 of 2: a value that does not match ApprovalTeamArn's @pattern, supplied on an approval-team-addressed member, is refused 400 ValidationException with the service's single fixed sentence 'Invalid Resource Arn' instead of AWS's per-member constraint-violation report.
Failing checks: mpa.delete-inactive-approval-team-version-session-arn-rejected (member Arn of DeleteInactiveApprovalTeamVersion, given a well-formed mpa SESSION ARN), mpa.list-sessions-unknown-team-in-own-account-not-found (member ApprovalTeamArn of ListSessions, given a team ARN with one character outside the team-name class).

AWS: Smithy — DeleteInactiveApprovalTeamVersion (DELETE /approval-teams/{Arn}/{VersionId}) takes Arn as a @required @httpLabel targeting com.amazonaws.mpa#ApprovalTeamArn, @length(20..2048) @pattern("^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$"); ListSessions (POST /approval-teams/{ApprovalTeamArn}/sessions/?List) takes ApprovalTeamArn as the same @required @httpLabel on the same target. Both declare ValidationException @httpError(400), whose only member is the @required Message (@length(max:1000), no jsonName, so it goes on the wire as 'Message' under restJson1). The model fixes no text, so the sentence is RECORDED behavior: for these two members AWS answers the standard constraint-violation report, not a service-authored sentence —
  1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+
Fixed text: everything outside the two quoted slots and the trailing pattern — '1 validation error detected: Value '' / '' at '' / '' failed to satisfy constraint: Member must satisfy regular expression pattern: ' — plus the pattern itself rendered WITHOUT its ^ and $ anchors. Variable parts: <value> is the rejected value exactly as the request carried it, and <member> is the input member's wire name in lowerCamel — 'arn' for DeleteInactiveApprovalTeamVersion$Arn, 'approvalTeamArn' for ListSessions$ApprovalTeamArn. (Do not read the recordings' concrete ARNs as part of the template; they are only the run's own values.) The checks also confirm this class is strictly the GRAMMAR class: the same operations answer a well-formed own-account ARN naming no team with 200 (the delete) and 404 ResourceNotFoundException 'The requested resource does not exist.' (the reads), so the two must stay distinguishable by their text.

Emulator: both refusals come back 400 / ValidationException with Message exactly 'Invalid Resource Arn'. Replay output: "a session-ARN delete answered 'Invalid Resource Arn'" and "ListSessions on an approval team ARN outside the documented pattern answered ('ValidationException', 'Invalid Resource Arn')". The crate deliberately funnels EVERY ARN-valued member into one service-level sentence: state.rs:4622-4640 defines INVALID_ARN_MESSAGE = "Invalid Resource Arn" / invalid_arn(), and both handlers raise it through the shared ordered screen crate::state::addressed_arn::screen_approval_team_arn (ops/delete_inactive_approval_team_version.rs and ops/list_sessions.rs:219-229, ops/start_approval_team_baseline.rs:166-182 use the same screen). The constraint boundary never sees these members because service.rs:201-235 (override_refusal) returns None and the handlers screen the ARN themselves. So the status, the code and the member name are right and only the sentence is wrong — but it is wrong for every approval-team-addressed member, not just these two operations.

Why: a client cannot tell WHICH member it got wrong or WHY. AWS's report names the rejected member and the pattern it must satisfy, which is what callers surface to users and what test suites and SDK-level retry/repair logic match on; 'Invalid Resource Arn' names neither, so a request carrying several ARN-valued members gives no clue which one failed, and any client asserting on the AWS text sees an unrecognised refusal. It also collapses the grammar class into one sentence shared with members whose recorded sentence really is 'Invalid Resource Arn' (e.g. CancelSession$SessionArn, see the resolved issue 20261127T110406Z-mpa-pre-handler-refusals-omit-the-modelled-validationexception, which recorded that text for CancelSession only) — so this service needs TWO wordings, chosen per member, not one.

Fix: the shared ARN VALIDATION/wording seam for approval-team-addressed members — crate::state::addressed_arn::screen_approval_team_arn and the message it builds (today crate::state::invalid_arn) — so a pattern violation of an ApprovalTeamArn member is reported with the constraint-violation template above, parameterised by the member's wire name (the screen already receives the operation name, so it must additionally be told, or derive, the member) and by the rejected value, with the grammar it reports taken from ApprovalTeamArn's @pattern minus the anchors. The existing INVALID_ARN_MESSAGE stays for the members whose recorded refusal is that sentence. Status 400 and code ValidationException are already correct and must not change. Equally acceptable is letting the framework constraint boundary refuse these members, provided the refusal is serialized through the modelled ValidationException so the text lands on the 'Message' member (the constraint named by the resolved issue above).

Cause 2 of 2: StartApprovalTeamBaseline on a well-formed, own-account approval-team ARN that no stored team carries is refused 404 ResourceNotFoundException with the service-wide sentence 'The requested resource does not exist.' instead of this operation's own 'A resource required to fulfill this request does not exist.'
Failing check: mpa.start-approval-team-baseline-unknown-own-team-rejected.

AWS: Smithy — StartApprovalTeamBaseline (POST /approval-teams/{Arn}/baseline) takes the same @required @httpLabel Arn (ApprovalTeamArn) plus the optional ApproverIds (@length(max:20)), and declares ResourceNotFoundException @httpError(404), whose only member is the @required Message (@length(max:1000)). The model fixes no text, so this is recorded behavior: an ARN inside the caller's account that names no team is answered 404 / ResourceNotFoundException with the wholly FIXED sentence 'A resource required to fulfill this request does not exist.' — no part of it is taken from the request (the ARN is not echoed, the member is not named). The same answer is given whether ApproverIds is absent or carries ids up to the modelled maximum of 20, and the recording keeps this distinct from the sentence the ARN-ADDRESSED reads answer for the very same ARN: ListSessions and GetApprovalTeam answer 404 with 'The requested resource does not exist.' (that part of the check passes today).

Emulator: both calls answer ('ResourceNotFoundException', 'The requested resource does not exist.', 404) — correct status and code, wrong sentence. ops/start_approval_team_baseline.rs:227-236 returns crate::state::resource_not_found(), the service-wide constructor whose text is the constant RESOURCE_NOT_FOUND_MESSAGE = "The requested resource does not exist." (state.rs:4586-4605), documented there as the single sentence for every ARN-addressed lookup; this operation is not an addressed lookup of the team but a write that REQUIRES it, and AWS words it accordingly.

Why: a client that branches on, logs or displays the not-found text — the normal handling of a 404 from a session start — is given the wrong class of explanation, and the service loses the distinction AWS keeps between 'the resource you addressed does not exist' (the reads) and 'a resource this request needs does not exist' (this write). Callers and conformance suites matching the AWS sentence see an unrecognised message.

Fix: the not-found wording used by StartApprovalTeamBaseline's handler (its own refusal path, not the shared constant): give this operation the 'required resource' sentence as its own constant in crate::state alongside RESOURCE_NOT_FOUND_MESSAGE, and leave resource_not_found() unchanged for GetApprovalTeam / ListSessions / the other ARN-addressed lookups the same check asserts still answer the old sentence. Status 404 and code ResourceNotFoundException are already correct. The refusal must also keep writing nothing to the store (the check verifies no baseline session was opened, which already holds).

Related open issues: none of the open mpa issues covers either cause — 20261207T200347Z (GetApprovalTeam maintainability, duplicated materialize_due rule), 20261208T100325Z (UpdateApprovalTeam's unsatisfiable M-of-N ordering) and 20261208T111748Z (bounded_message cutting non-ASCII messages in BYTES) are different causes.

Traces: mpa.delete-inactive-approval-team-version-session-arn-rejected, mpa.list-sessions-unknown-team-in-own-account-not-found (cause 1); mpa.start-approval-team-baseline-unknown-own-team-rejected (cause 2).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### mpa` (22/25 passed; these 3 are the mismatches).

Cause 1 — DeleteInactiveApprovalTeamVersion$Arn
  check: mpa.delete-inactive-approval-team-version-session-arn-rejected (verdict mismatch)
  assertion: `assert PATTERN_ERROR.fullmatch(message or "")` -> AssertionError: a session-ARN delete answered 'Invalid Resource Arn'
  request: DELETE of Arn=arn:<partition>:mpa:us-east-1:<account>:session/<team>/<id> (a well-formed mpa SESSION ARN, i.e. the wrong resource kind for this member), VersionId="1"
  expected (AWS/recorded): HTTP 400, x-amzn-errortype ValidationException, body Message =
    1 validation error detected: Value '<the session ARN sent>' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+
  actual (emulator): HTTP 400, ValidationException, Message = 'Invalid Resource Arn'
  control that passes: the same delete with a well-formed approval-team ARN naming no team answers 200.

Cause 1 — ListSessions$ApprovalTeamArn
  check: mpa.list-sessions-unknown-team-in-own-account-not-found (verdict mismatch)
  assertion: `assert got == ("ValidationException", MALFORMED.format(value=bad_arn))` -> AssertionError: ListSessions on an approval team ARN outside the documented pattern answered ('ValidationException', 'Invalid Resource Arn')
  request: ApprovalTeamArn = a well-formed own-account approval-team ARN with a single trailing '!' (outside [a-zA-Z0-9._-]+)
  expected: ValidationException with Message =
    1 validation error detected: Value '<that ARN>' at 'approvalTeamArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+
  actual: ValidationException with Message = 'Invalid Resource Arn'
  (fixed text vs values: the only variable parts are the rejected value and the member name 'arn' / 'approvalTeamArn'; the pattern is reported unanchored.)

Cause 2 — StartApprovalTeamBaseline
  check: mpa.start-approval-team-baseline-unknown-own-team-rejected (verdict mismatch)
  assertion: `assert bare == ("ResourceNotFoundException", REQUIRED_MISSING, 404)` -> AssertionError: a baseline for an unknown team answered ('ResourceNotFoundException', 'The requested resource does not exist.', 404)
  requests: POST /approval-teams/{Arn}/baseline with Arn = a well-formed own-account approval-team ARN naming no team, once with no ApproverIds and once with 20 ApproverIds (the modelled maximum)
  expected: HTTP 404, ResourceNotFoundException, Message = 'A resource required to fulfill this request does not exist.' (wholly fixed text, nothing from the request)
  actual: HTTP 404, ResourceNotFoundException, Message = 'The requested resource does not exist.'
  controls in the same check that already hold: ListSessions and GetApprovalTeam on the same ARN answer 404 'The requested resource does not exist.', and no baseline session is opened.

Code evidence (checkout at the cloned finder branch):
  - services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4622-4640 — INVALID_ARN_MESSAGE = "Invalid Resource Arn" and invalid_arn(), documented as the ONE sentence for every ARN-valued member, naming neither member nor grammar.
  - .../src/ops/list_sessions.rs:219-229 and .../src/ops/start_approval_team_baseline.rs:166-182 — both handlers raise that sentence through crate::state::addressed_arn::screen_approval_team_arn, deliberately off the framework constraint boundary; DeleteInactiveApprovalTeamVersion uses the same screen.
  - .../src/service.rs:201-235 — override_refusal returns None and documents that every ARN-valued member is taken off the constraint boundary, which is why the framework's constraint-violation wording is never produced.
  - .../src/state.rs:4586-4605 — RESOURCE_NOT_FOUND_MESSAGE / resource_not_found(), the service-wide 404 sentence.
  - .../src/ops/start_approval_team_baseline.rs:227-236 — the unknown-team branch returning crate::state::resource_not_found().
  - Smithy: services/service-com-amazonaws-mpa-awsfluffycoreservice/smithy-model/com-amazonaws-mpa-awsfluffycoreservice.json — ApprovalTeamArn @length(20..2048) @pattern(^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$); ValidationException @httpError(400) / ResourceNotFoundException @httpError(404), each with a single @required Message @length(max:1000).

## Steps to Reproduce
1. Clone this checkout and boot the emulator; point a botocore/SDK client at it with region us-east-1 (mpa approval teams are us-east-1 only).
2. Cause 1a: call DeleteInactiveApprovalTeamVersion with VersionId="1" and Arn set to a well-formed mpa SESSION ARN in the caller's own account (arn:aws:mpa:us-east-1:<account>:session/<name>/<id>). Observe 400 ValidationException with Message 'Invalid Resource Arn'; AWS answers "1 validation error detected: Value '<that ARN>' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+".
3. Cause 1b: call ListSessions with ApprovalTeamArn = arn:aws:mpa:us-east-1:<account>:approval-team/<name>! (one character outside [a-zA-Z0-9._-]). Observe the same 'Invalid Resource Arn'; AWS reports the constraint violation at member 'approvalTeamArn'.
4. Control for cause 1: repeat step 2 with a well-formed approval-team ARN that names no team — it answers 200 — and call GetApprovalTeam on it: 404 'The requested resource does not exist.' The grammar class and the not-found class must stay distinguishable by their text.
5. Cause 2: call StartApprovalTeamBaseline with Arn = a well-formed own-account approval-team ARN naming no team, first with no ApproverIds, then with 20 distinct ApproverIds. Both answer 404 ResourceNotFoundException with Message 'The requested resource does not exist.'; AWS answers 404 with 'A resource required to fulfill this request does not exist.' Then confirm ListSessions/GetApprovalTeam on that ARN still answer 'The requested resource does not exist.' and that no session was created.
6. After the fix, re-replay the behavioral checks mpa.delete-inactive-approval-team-version-session-arn-rejected, mpa.list-sessions-unknown-team-in-own-account-not-found and mpa.start-approval-team-baseline-unknown-own-team-rejected; all three must pass.
