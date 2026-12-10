Issue-Source: trace-sweep-divergence
Issue-Trace: events-put-events-endpoint-id-needs-one-dot-between-labels
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-put-events-endpoint-id-needs-one-dot-between-labels put-targets-api-gateway-header-value-length-bound events-event-bus-resource-policy-cross-account-permission events-list-api-destinations-next-token-length events-list-targets-by-rule-rule-name-outside-pattern-rejected list-archives-next-token-length-bound
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|PutEvents|4xx->4xx|$.__type
Issue-Key: events|PutEvents|4xx->4xx|$.message
Issue-Key: events|PutEvents|4xx->4xx|status
Issue-Key: events|PutTargets|2xx->4xx|$.FailedEntries
Issue-Key: events|PutTargets|2xx->4xx|$.FailedEntryCount
Issue-Key: events|PutTargets|2xx->4xx|status
Issue-Key: events|ListTargetsByRule|2xx->2xx|$.Targets[Id="control-char"]
Issue-Key: events|ListTargetsByRule|2xx->2xx|$.Targets[Id="over-limit"]
Issue-Key: events|DescribeEventBus|2xx->2xx|$.Policy
Issue-Key: events|ListApiDestinations|4xx->4xx|$.message
Issue-Key: events|ListTargetsByRule|4xx->4xx|$.message
Issue-Key: events|ListArchives|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2516e17b76e5b893c245e1aec7be47710f0c3323

# events: 6 causes — refusal wording, clause order, bus-policy rendering, endpoint-id routing and an over-strict PutTargets header gate

> _Note: this issue was identified against the code base at commit `2516e17b76e5b893c245e1aec7be47710f0c3323`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Six net-new root causes in the EventBridge (events) wire surface, all in what a response CARRIES rather than whether a resource exists: a refusal served on the wrong channel, a refusal AWS does not make, a rendered policy document, and three divergences in the text/ordering of a refusal message. Numbered so each is closed on its own.

Cause 1 of 6: a PutEvents request carrying an invalid EndpointId is answered 404 'UnknownService' by the gateway instead of the service's 400 ValidationException.
AWS: Smithy: PutEvents.EndpointId -> EndpointId @length 1..50 @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$ (exactly one dot between two label parts); PutEvents models only InternalException (500), so a member-constraint violation travels on the protocol ValidationException channel. Recorded behavior: the request reaches the events service and is refused 400 ValidationException with the fixed form "1 validation error detected: Value '<the endpointId the request carried>' at 'endpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9\\-]+[\\.][A-Za-z0-9\\-]+$" — the fixed text is the "N validation error(s) detected: Value ... at 'endpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." frame, and the only variable part is the value taken from the request (the pattern quoted is the modeled one).
Emulator: answers 404 with $.__type 'UnknownService' and $.message "no emulated service is registered for 'awsevents'" — the request is never dispatched to the events service at all. Hypothesis: when the endpoint-id form puts the call on a host other than the standard events host, the gateway's service resolution falls back to the X-Amz-Target prefix ('awsevents', which is the target prefix shared by the cloudwatchevents and eventbridge crates) and finds no registration for that token.
Why: a client exercising EventBridge global endpoints gets a transport-looking 404 for what AWS reports as a modeled input-validation failure — the error type, status and message are all wrong, SDK error classification routes it as a nonexistent service rather than a retry-less client error, and no PutEvents call made through the endpoint-id form can work at all.
Fix: the gateway/dispatch layer's service resolution for the events endpoint-id host form (it must resolve to the events service instead of falling back to the ambiguous 'awsevents' target prefix), plus the EndpointId @pattern gate in the PutEvents handler's request validation (services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events.rs) so the resolved request is refused with the wording above.
Traces: events-put-events-endpoint-id-needs-one-dot-between-labels#task#2.

Cause 2 of 6: PutTargets refuses API Gateway targets whose HttpParameters header values AWS accepts, and ListTargetsByRule is consequently missing them.
AWS: Smithy: Target.HttpParameters.HeaderParameters -> HeaderParametersMap with value HeaderValue @length 0..512 @pattern ^[ \t]*[\x20-\x7E]+([ \t]+[\x20-\x7E]+)*[ \t]*$; PutTargets output {FailedEntryCount default 0, FailedEntries}. Recorded behavior: on an execute-api (API Gateway) target, EventBridge does NOT enforce those member constraints on a header VALUE — a value past the 512-character bound and a value containing a control character are both accepted, each PutTargets answering 200 with FailedEntryCount 0 and FailedEntries [], and ListTargetsByRule then returning both targets with their header values verbatim.
Emulator: both PutTargets calls are refused — status 200 -> 400 with $.FailedEntryCount and $.FailedEntries missing — and the following ListTargetsByRule is missing both targets entirely.
Why: a client whose API Gateway target carries a long or binary-ish header value cannot attach it here at all, so a rule that works in production cannot be built in the emulator, and the subsequent read of the rule's targets disagrees with AWS. Note the tension with open issue 20261127T115057Z-events-5-causes-putevents-accepts-an-over-deep (that issue requires HttpParameters on a NON-HTTP target to be refused as an unsupported parameter, and a control character in queryStringParameters to be refused): the gate must be NARROWED to those cases, not removed — header values on an API Gateway/ApiDestination target are not length- or pattern-checked.
Fix: the PutTargets handler's per-target validation (src/ops/put_targets.rs) — stop applying the HeaderValue @length/@pattern constraints to HttpParameters.HeaderParameters values on API Gateway/ApiDestination targets, keeping the target-type support rule that precedes them.
Traces: put-targets-api-gateway-header-value-length-bound#task#8 (and #task#9, the second refused PutTargets in the same cluster) and #task#11 (the ListTargetsByRule read that is missing both targets).

Cause 3 of 6: DescribeEventBus renders an account-id Principal in the bus resource policy as the account-root ARN.
AWS: Smithy: PutPermission.Principal -> Principal @length 1..12 @pattern ^(\d{12}|\*)$ — the grant's principal is either a bare 12-digit account id or "*". Recorded behavior: DescribeEventBus' Policy document carries the statement's Principal exactly as granted, {"AWS": "<the 12-digit account id>"}; everything else in the statement (Version, Sid, Effect, Action, Resource) matched.
Emulator: the Policy document renders {"AWS": "arn:aws:iam::<account id>:root"} — the bare account id is expanded into an account-root ARN AWS never writes here ($.Policy value_mismatch, status 200 both sides; the account id, Sid and bus ARN in the recording are per-run values, only the ARN wrapping is the defect).
Why: a client that reads DescribeEventBus Policy to diff, audit or re-submit the bus policy sees a principal form real EventBridge does not produce, so policy comparison and IaC drift detection report a difference that does not exist, and the document cannot be fed back through the modeled ^(\d{12}|\*)$ principal form. Open issue 20261207T143106Z-events-3-causes-describeeventbus-renders-an-account-id describes the same rendering from the BEHAVIORAL corpus, but it carries no wire replay key, so this fixture step is unowned; one fix closes both, and this issue is what re-replays the wire step.
Fix: the bus-policy statement construction in the events state layer (the permission_statement helper used by PutPermission) and the DescribeEventBus Policy rendering — store and report the Principal exactly as received, expanding nothing.
Traces: events-event-bus-resource-policy-cross-account-permission#task#4.

Cause 4 of 6: ListApiDestinations refuses a NextToken past the modeled bound with a handler-authored one-sentence message instead of the boundary validator's multi-clause message.
AWS: Smithy: ListApiDestinations.NextToken -> NextToken @length 1..2048, and the operation models only InternalException (500), so a length violation travels on the protocol ValidationException channel. Recorded behavior: the refusal is a MULTI-clause validation message — 400 with "2 validation errors detected: Value '<the NextToken the request carried>' ..." followed by one "failed to satisfy constraint: ..." clause per violated constraint. The fixed text is the "<N> validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: <constraint>; ..." frame and the constraint sentences; the value is the token from the request (the recorded run's token is a generated filler string and is not part of the requirement).
Emulator: the status matches (400) but the message does not ($.message value_mismatch on all three affected steps). Hypothesis: the handler short-circuits every NextToken it cannot decode to the single constant message — src/ops/list_api_destinations.rs:151-161 returns crate::state::INVALID_NEXT_TOKEN ("Parameter NextToken is not valid.") — so an over-long token never reaches the boundary validator that renders the multi-clause enumeration AWS answers. Note the contrast with Cause 6: AWS uses the "Parameter NextToken is not valid. Reason: ..." form for a token that is WITHIN the length bound but undecodable, and the "N validation errors detected" form for one that violates a modeled member constraint, so the two forms must not be collapsed into one.
Fix: the NextToken handling in the ListApiDestinations handler plus the shared request-boundary constraint validator — let the modeled @length 1..2048 be evaluated (and enumerated with every other violated constraint of the request) before the handler's decode-failure path runs.
Traces: events-list-api-destinations-next-token-length#task#9 (cluster also covers #task#10 and #task#11).

Cause 5 of 6: a multi-clause validation message lists its clauses in the wrong order — the length clause is emitted before the pattern clause.
AWS: Smithy: ListTargetsByRule.Rule -> RuleName required, @length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$. Recorded behavior: a value that violates BOTH constraints is refused 400 with both clauses in ONE message, the PATTERN clause first: "2 validation errors detected: Value '<value>' at 'rule' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_A-Za-z0-9]+; Value '<value>' at 'rule' failed to satisfy constraint: Member must have length less than or equal to 64". The fixed text is that frame and both constraint sentences; the only variable part is the value repeated from the request.
Emulator: same status (400) and same two clauses, but ordered length-first then pattern: "... failed to satisfy constraint: Member must have length less than or equal to 64; Value '<value>' at 'rule' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_A-Za-z0-9]+".
Why: the message is a requirement, and clients (and test suites) match on it as a whole string; a differently ordered enumeration fails an equality or prefix match even though the same constraints were violated. The ordering is service-wide, so this affects every events operation whose input violates more than one constraint.
Fix: the shared request-boundary constraint validator that renders the "N validation errors detected" message — emit the per-member clauses in AWS's constraint order (pattern before length) rather than in the order the validator happens to evaluate them.
Traces: events-list-targets-by-rule-rule-name-outside-pattern-rejected#task#6.

Cause 6 of 6: ListArchives' undecodable-NextToken refusal omits the "Reason: ..." sentence AWS appends.
AWS: Smithy: ListArchives.NextToken -> NextToken @length 1..2048; ListArchives models InternalException (500) and ResourceNotFoundException (400), so the token refusal travels on the ValidationException channel. Recorded behavior: a token within the length bound that the service cannot decode is refused 400 with the message 'Parameter NextToken is not valid. Reason: Malformed request.' — both sentences are fixed text, with no value from the request.
Emulator: same status (400) but the message is 'Parameter NextToken is not valid.' — the "Reason: Malformed request." sentence is missing. Code path: src/ops/list_archives.rs:179-189 returns the shared constant crate::state::INVALID_NEXT_TOKEN, which carries only the first sentence (the same constant is used by the other events listings, so the omission is service-wide).
Why: the error message is a requirement; a client matching the documented refusal text (or logging it for diagnosis) gets a different string, and the diagnostic half of the message — which distinguishes a malformed token from an expired one — is simply absent.
Fix: the shared INVALID_NEXT_TOKEN constant in the events state layer (and any listing that formats its own token refusal) — carry the full 'Parameter NextToken is not valid. Reason: Malformed request.' text.
Traces: list-archives-next-token-length-bound#task#6.

Note on the bootstrap gate: get_bootstrap_status() reports NO pending services (it lists crate tokens such as `service-com-amazonaws-eventbridge-awsevents` rather than the wire's `events` token), and the corpus replayed 1592/1610 steps green against a serving emulator, so these are fidelity findings on a stood-up service.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 1610 steps, 1592 passed, 18 mismatched, score 98.9%, bootstrap_signal false. All six clusters have stub_path empty and owned_by empty (net-new, unowned).

Cause 1 — fixture events-put-events-endpoint-id-needs-one-dot-between-labels, step task#2 (PutEvents):
  status: expected 400, got 404
  $.__type: expected 'ValidationException', got 'UnknownService'
  $.message: expected "1 validation error detected: Value '<endpointId>' at 'endpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9\\-]+[\\.][A-Za-z0-9\\-]+$", got "no emulated service is registered for 'awsevents'" (the recorded endpointId was a generated probe value; the frame and the pattern are the requirement).

Cause 2 — fixture put-targets-api-gateway-header-value-length-bound:
  steps task#8 and task#9 (PutTargets): status: expected 200, got 400; $.FailedEntries: missing (expected []); $.FailedEntryCount: missing (expected 0).
  step task#11 (ListTargetsByRule): $.Targets[Id="control-char"] missing (expected the execute-api target whose HttpParameters.HeaderParameters value ends in a \x01 control character) and $.Targets[Id="over-limit"] missing (expected the execute-api target whose header value exceeds the modeled 512-character HeaderValue bound).

Cause 3 — fixture events-event-bus-resource-policy-cross-account-permission, step task#4 (DescribeEventBus), status 200 both sides:
  $.Policy value_mismatch — expected Principal {"AWS":"<12-digit account id>"}, got {"AWS":"arn:aws:iam::<same account id>:root"} inside an otherwise identical statement (Version 2012-10-17, Sid, Effect Allow, Action events:PutEvents, Resource the bus ARN).

Cause 4 — fixture events-list-api-destinations-next-token-length, step task#9 (ListApiDestinations; cluster also task#10, task#11), status 400 both sides:
  $.message value_mismatch — expected a message beginning "2 validation errors detected: Value '<the over-long NextToken>' ..." (the replay report clips the expected string after the token value, so the two clauses are the constraints that token violates); the emulator's message differs. Emulator code path: services/service-com-amazonaws-eventbridge-awsevents/src/ops/list_api_destinations.rs:151-161 -> crate::state::INVALID_NEXT_TOKEN.

Cause 5 — fixture events-list-targets-by-rule-rule-name-outside-pattern-rejected, step task#6 (ListTargetsByRule), status 400 both sides:
  $.message value_mismatch — expected "2 validation errors detected: Value '<value>' at 'rule' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_A-Za-z0-9]+; Value '<value>' at 'rule' failed to satisfy constraint: Member must have length less than or equal to 64"; got the same two clauses with the length clause FIRST and the pattern clause second. (The recorded value was a rule ARN passed where a rule name belongs; only the clause order diverges.)

Cause 6 — fixture list-archives-next-token-length-bound, step task#6 (ListArchives), status 400 both sides:
  $.message value_mismatch — expected 'Parameter NextToken is not valid. Reason: Malformed request.', got 'Parameter NextToken is not valid.'. Emulator code path: src/ops/list_archives.rs:179-189 -> crate::state::INVALID_NEXT_TOKEN.

Smithy model consulted: services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json — PutEvents (Entries @length 1..10, EndpointId @length 1..50 @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$, errors: InternalException only), PutTargets/ListTargetsByRule signatures, HeaderParametersMap + HeaderValue (@length 0..512, printable-ASCII @pattern), ListApiDestinations/ListArchives NextToken (@length 1..2048), RuleName (@length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$), PutPermission.Principal (@length 1..12, @pattern ^(\d{12}|\*)$).

## Steps to Reproduce
Cause 1:
1. Call PutEvents with EndpointId set to a value with NO dot (e.g. 'probeaaaaprobebbbb') and one valid entry, as an SDK configured for an EventBridge global endpoint does — expect 400 ValidationException naming the 'endpointId' pattern; observe 404 UnknownService "no emulated service is registered for 'awsevents'".

Cause 2:
1. PutRule <rule> on a bus; create an API Gateway (execute-api) target ARN.
2. PutTargets <rule> with a target Id=over-limit, Arn=<execute-api ARN>, HttpParameters.HeaderParameters={'x-audit': <a value longer than 512 characters>} — expect 200 with FailedEntryCount 0 and FailedEntries []; observe 400.
3. PutTargets <rule> with a target Id=control-char and the same header key whose value contains a control character (e.g. trailing \x01) — expect 200 with FailedEntryCount 0; observe 400.
4. ListTargetsByRule Rule=<rule> — expect both targets with their header values verbatim; observe neither.

Cause 3:
1. CreateEventBus Name=<bus>.
2. PutPermission EventBusName=<bus> Action=events:PutEvents Principal=<a 12-digit account id> StatementId=<sid>.
3. DescribeEventBus Name=<bus> and parse Policy — expect the statement's Principal {"AWS": "<that account id>"}; observe {"AWS": "arn:aws:iam::<that account id>:root"}.

Cause 4:
1. ListApiDestinations NextToken=<a string longer than 2048 characters> — expect 400 ValidationException whose message begins "2 validation errors detected: Value '<token>' ..." and enumerates every violated constraint; observe 400 with the single-sentence 'Parameter NextToken is not valid.' form.

Cause 5:
1. ListTargetsByRule Rule=<a value that both exceeds 64 characters and contains characters outside [\.\-_A-Za-z0-9] — e.g. a full rule ARN> — expect 400 with the pattern clause first and the length clause second; observe the two clauses in the opposite order.

Cause 6:
1. ListArchives NextToken=<a short, undecodable token within the 2048-character bound> — expect 400 'Parameter NextToken is not valid. Reason: Malformed request.'; observe 'Parameter NextToken is not valid.'
