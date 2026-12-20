Issue-Source: trace-sweep-divergence
Issue-Trace: events-create-archive-name-and-source-arn-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-create-archive-name-and-source-arn-pattern events-list-replays-name-prefix-and-source-arn-patterns events-list-replays-event-source-arn-length-at-and-over-1600 events-start-replay-name-and-description-patterns events-update-api-destination-name-and-description-pattern
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|CreateArchive|4xx->4xx|$.message
Issue-Key: events|ListReplays|4xx->4xx|$.message
Issue-Key: events|ListReplays|4xx->2xx|$.__type
Issue-Key: events|ListReplays|4xx->2xx|$.message
Issue-Key: events|ListReplays|4xx->2xx|status
Issue-Key: events|StartReplay|4xx->4xx|$.message
Issue-Key: events|UpdateApiDestination|4xx->4xx|$.__type
Issue-Key: events|UpdateApiDestination|4xx->4xx|$.message
Issue-Key: events|StartReplay|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 8cd5700a8b31ef856b7dfbca0b4bea62bb629f98

# events: 4 causes — modeled member constraints unenforced or outranked by resource lookups, and ARN pattern clauses lose their anchors

> _Note: this issue was identified against the code base at commit `8cd5700a8b31ef856b7dfbca0b4bea62bb629f98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartReplay

## Description
Four net-new root causes in the EventBridge (events) wire surface, all about WHEN a modeled member constraint is evaluated and HOW the resulting refusal is worded. Six replayed fixture steps across CreateArchive, ListReplays, StartReplay and UpdateApiDestination. Numbered so each is closed on its own; causes 1 and 3 each cover two fixtures that share one defect, and BOTH of each cause's fixtures must be re-replayed.

Cause 1 of 4: the pattern clause of a validation refusal quotes the ARN-typed members' regular expression with its leading ^ and trailing $ stripped.
AWS: Smithy: CreateArchive.EventSourceArn -> EventBusArn @required @length 1..1600 @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$ ; ListReplays.EventSourceArn -> ArchiveArn @length 1..1600 with the same @pattern. Neither operation models a client input error (CreateArchive: ConcurrentModification/InvalidEventPattern/LimitExceeded/ResourceAlreadyExists/ResourceNotFound/Internal; ListReplays: InternalException only), so a member-constraint violation travels on the protocol ValidationException channel. Recorded behavior: the refusal is 400 with the message "1 validation error detected: Value '<the value the request carried>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$" — the fixed text is the "N validation error(s) detected: Value ... at ... failed to satisfy constraint: Member must satisfy regular expression pattern: ..." frame AND the quoted pattern, which for these ARN-typed members is quoted WITH its anchors; the only variable part is the value echoed from the request (the recorded ARNs are per-run probe values).
Emulator: same status (400) and the same frame, but the quoted pattern is the anchorless "arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+" — the ^ and the $ are both missing ($.message value_mismatch, status 400 on both sides). Hypothesis: the clause renderer normalizes every @pattern it quotes by dropping surrounding anchors. That cannot simply be reversed globally: open issue 20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus records that AWS quotes RuleName's pattern WITHOUT anchors ([\.\-_A-Za-z0-9]+) and that the same renderer also orders multi-clause messages wrongly — so the renderer must reproduce each member's pattern as AWS quotes it for that member, not apply one stripping rule to all. The same anchorless rendering is what the ListApiDestinations.ConnectionArn and ListArchives.EventSourceArn clusters in that issue show, so those steps are covered there; the two steps here are unowned.
Why: the error message is a requirement. A client (or conformance test) that matches the refusal text, or that re-uses the quoted pattern to pre-validate input locally, gets a regex that is NOT the one the service enforces — an unanchored pattern accepts any value with a matching substring, so client-side pre-validation built from the message silently admits values the service refuses.
Fix: the shared request-boundary constraint validator that renders the "N validation error(s) detected" message for this service — quote the member's pattern as AWS quotes it (anchors preserved for the ARN-typed members EventBusArn/ArchiveArn), rather than stripping anchors from every pattern.
Traces: events-create-archive-name-and-source-arn-pattern#task#3 (CreateArchive) and events-list-replays-name-prefix-and-source-arn-patterns#task#3 (ListReplays).

Cause 2 of 4: ListReplays accepts an EventSourceArn that is within the 1600-character bound but is not a usable archive ARN, answering a 200 listing where AWS refuses it.
AWS: Smithy: ListReplays.EventSourceArn -> ArchiveArn @length 1..1600 @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$ ; ListReplays models only InternalException (500), so the refusal travels on the ValidationException channel. Recorded behavior: a value AT the 1600-character length bound (so the @length and the loose @pattern are both satisfied) whose resource portion is not an archive reference the service recognizes is refused 400 ValidationException with the message 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.' — both sentences are fixed text carrying nothing from the request. The over-bound sibling value (past 1600) is refused by the length constraint and already matches.
Emulator: the call is answered 200 with a replay listing — status: expected 400, got 200; $.__type missing (expected 'ValidationException'); $.message missing (expected 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.'). Code path: the handler's archive-ARN gate (services/service-com-amazonaws-eventbridge-awsevents/src/ops/list_replays.rs:184-192) delegates to crate::state::archive_name_in_arn (src/state.rs:1898-1901), which accepts ANY string containing a ':archive/' segment with a non-empty, otherwise unconstrained remainder — so an at-bound value AWS does not accept as an archive ARN passes the gate and becomes a filter that matches nothing.
Why: the caller is told the filter succeeded and simply matched no replay, when AWS tells them the parameter itself is unusable. A client that builds an EventSourceArn incorrectly sees an empty page and concludes the archive has no replays, instead of getting the client error that tells it the ARN is wrong — a silent wrong answer rather than a reported failure.
Fix: the ListReplays handler's EventSourceArn validation and the shared archive-ARN recognizer in the events state layer (archive_name_in_arn) — hold the resource portion to what EventBridge accepts as an archive reference before using it as a filter, and refuse anything else with the 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.' wording the handler already has for a non-archive ARN.
Traces: events-list-replays-event-source-arn-length-at-and-over-1600#task#4.

Cause 3 of 4: a Description containing a newline is not refused — the modeled @pattern .* is treated as vacuous, so the call falls through to a resource lookup and is refused for the wrong reason, with the wrong error type.
AWS: Smithy: StartReplay.Description -> ReplayDescription @length 0..512 @pattern .* ; UpdateApiDestination.Description -> ApiDestinationDescription @length 0..512 @pattern .* . The pattern is matched against the WHOLE value with '.' not matching a line terminator, so a description carrying an embedded \n violates it. Neither operation models a client input error for it (StartReplay: InvalidEventPattern/LimitExceeded/ResourceAlreadyExists/ResourceNotFound/Internal; UpdateApiDestination: ConcurrentModification/LimitExceeded/ResourceNotFound/Internal), so it travels on the ValidationException channel, and it is decided at the request boundary BEFORE any resource is resolved. Recorded behavior: 400 ValidationException with "1 validation error detected: Value '<the description the request carried, newline included>' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .*" — fixed text is that frame plus the quoted pattern; the only variable part is the description echoed from the request.
Emulator: neither call is refused at the boundary. StartReplay answers 400 ValidationException 'Parameter EventSourceArn is not valid. Reason: Archive <archive name> does not exist.' (the probe's archive deliberately does not exist), and UpdateApiDestination answers 400 ResourceNotFoundException "Failed to update the api-destination(s). An api-destination '<name>' does not exist." (the probe's destination deliberately does not exist) — so in both cases the newline passed validation and the handler reached its existence lookup. Hypothesis: the boundary validator short-circuits the pattern '.*' as always-matching (or matches it unanchored / with '.' matching \n), so no multi-line value can ever violate it.
Why: a client that submits a multi-line description is told the archive or the api-destination does not exist — a resource error, which it will try to fix by creating the resource — when the actual fault is in a field of the request. The error TYPE diverges too (ResourceNotFoundException vs ValidationException), so SDK error classification and any catch-by-type retry logic branch wrongly; and when the resource DOES exist the invalid description is accepted and stored, which real EventBridge never does.
Fix: the shared request-boundary constraint validator's @pattern evaluation — anchor the match over the whole value and do not let '.' match a line terminator, so '.*' rejects a value containing \n, and evaluate it before the handler's resource lookups.
Traces: events-start-replay-name-and-description-patterns#task#2 (StartReplay) and events-update-api-destination-name-and-description-pattern#task#3 (UpdateApiDestination).

Cause 4 of 4: StartReplay resolves the archive before the Destination event bus, so a replay into a non-existent bus is reported as a bad EventSourceArn instead of a missing event bus.
AWS: Smithy: StartReplay.Destination -> ReplayDestination @required (its Arn is the bus the events are replayed onto) and StartReplay.EventSourceArn -> ArchiveArn @required; StartReplay models ResourceNotFoundException (400) among its errors. Recorded behavior: when the Destination names an event bus that does not exist, the call is refused 400 ResourceNotFoundException with the message 'Event bus <bus name> does not exist.' — fixed text is 'Event bus ' ... ' does not exist.' and the single variable part is the bus name taken from the Destination ARN in the request — even though the request's EventSourceArn also names a non-existent archive. The destination bus is therefore resolved BEFORE the event source.
Emulator: answers 400 with $.__type 'ValidationException' (expected 'ResourceNotFoundException') and the message 'Parameter EventSourceArn is not valid. Reason: Archive <archive name> does not exist.' (expected 'Event bus <bus name> does not exist.') — the archive lookup runs first and short-circuits, so the missing destination bus is never reported. (Note: the archive-does-not-exist reason itself is now what open behavioral issue 20261217T103557Z-events-startreplay-naming-a-non-existent-archive-is asked for; what diverges here is which resource is resolved first and the resulting error type, which that issue does not cover and for which it carries no wire replay key.)
Why: the client is pointed at the wrong resource. An automated replay driver that creates or re-enables the archive named in a 'does not exist' reason will fix nothing, because the resource actually missing is the destination bus; and the error type is wrong (ValidationException is not retriable/resource-shaped, ResourceNotFoundException is), so type-based handling takes the wrong branch.
Fix: the StartReplay handler's resolution order — resolve and refuse the Destination event bus (ResourceNotFoundException 'Event bus <name> does not exist.') before resolving the EventSourceArn archive, keeping the archive refusal for requests whose destination bus exists.
Traces: events-start-replay-name-and-description-patterns#task#3.

Bootstrap gate: get_bootstrap_status() reports NO pending services (it lists crate tokens such as service-com-amazonaws-eventbridge-awsevents rather than the wire's 'events' token), and the corpus replayed 1728/1750 steps green against a serving emulator (bootstrap_signal false), so all four causes are fidelity findings on a stood-up service.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, steps_total 1750, steps_passed 1728, steps_mismatched 22, steps_blocked 0, steps_errored 0, score 98.7%, bootstrap_signal false, divergence_count 13. All six clusters below have stub_path empty and owned_by empty (net-new, unowned); the other seven clusters are owned by 20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus.md and are not refiled here.

Cause 1 — fixture events-create-archive-name-and-source-arn-pattern, step task#3 (CreateArchive), status 400 both sides:
  $.message value_mismatch — expected "1 validation error detected: Value '<event-bus ARN the request carried>' at 'eventSourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$", got the identical string with the pattern rendered as "arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+" (leading ^ and trailing $ removed).
  divergence_key: service=events|CreateArchive|status=400->400|keys=$.message
  Same rendering, fixture events-list-replays-name-prefix-and-source-arn-patterns, step task#3 (ListReplays), status 400 both sides: expected the anchored ^arn:aws...$ pattern in the 'eventSourceArn' clause, got the anchorless form. divergence_key: service=events|ListReplays|status=400->400|keys=$.message
  (The ARNs in both recordings are per-run probe values; the frame and the quoted pattern are the requirement.)

Cause 2 — fixture events-list-replays-event-source-arn-length-at-and-over-1600, step task#4 (ListReplays):
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.', got None)
  divergence_key: service=events|ListReplays|status=400->200|keys=$.__type,$.message,status
  Emulator code path: services/service-com-amazonaws-eventbridge-awsevents/src/ops/list_replays.rs:184-192 -> crate::state::archive_name_in_arn (src/state.rs:1898-1901), which requires only a ':archive/' split with a non-empty remainder.

Cause 3 — fixture events-start-replay-name-and-description-patterns, step task#2 (StartReplay), status 400 both sides:
  $.message value_mismatch — expected "1 validation error detected: Value 'first line\nsecond line' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .*", got 'Parameter EventSourceArn is not valid. Reason: Archive <probe archive name> does not exist.'
  divergence_key: service=events|StartReplay|status=400->400|keys=$.message
  Same defect, fixture events-update-api-destination-name-and-description-pattern, step task#3 (UpdateApiDestination), status 400 both sides:
  $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
  $.message: expected "1 validation error detected: Value 'Forwards order events.\nSecond line.' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .*", got "Failed to update the api-destination(s). An api-destination '<probe destination name>' does not exist."
  divergence_key: service=events|UpdateApiDestination|status=400->400|keys=$.__type,$.message
  (The two recorded descriptions are probe text; what is required is that a description containing a newline is refused by the '.*' pattern clause at the boundary. The archive/destination names in the emulator's answers are per-run probe values.)

Cause 4 — fixture events-start-replay-name-and-description-patterns, step task#3 (StartReplay), status 400 both sides:
  $.__type: value_mismatch (expected 'ResourceNotFoundException', got 'ValidationException')
  $.message: value_mismatch (expected 'Event bus <probe bus name> does not exist.', got 'Parameter EventSourceArn is not valid. Reason: Archive <probe archive name> does not exist.')
  divergence_key: service=events|StartReplay|status=400->400|keys=$.__type,$.message

Smithy model consulted: services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json — CreateArchive (ArchiveName @length 1..48 @pattern ^[\.\-_A-Za-z0-9]+$, EventSourceArn -> EventBusArn @required @length 1..1600 @pattern ^arn:aws...:.+\/.+$, Description @length 0..512 @pattern .*; errors ConcurrentModification/Internal/InvalidEventPattern/LimitExceeded/ResourceAlreadyExists/ResourceNotFound), ListReplays (NamePrefix @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, EventSourceArn -> ArchiveArn @length 1..1600, NextToken @length 1..2048, Limit 1..100; errors InternalException only), StartReplay (ReplayName @required, Description -> ReplayDescription @length 0..512 @pattern .*, EventSourceArn -> ArchiveArn @required, EventStartTime/EventEndTime/Destination @required; errors Internal/InvalidEventPattern/LimitExceeded/ResourceAlreadyExists/ResourceNotFound), UpdateApiDestination (Name @required @length 1..64, Description -> ApiDestinationDescription @length 0..512 @pattern .*, ConnectionArn @pattern ^arn:aws...:connection\/...$; errors ConcurrentModification/Internal/LimitExceeded/ResourceNotFound).

## Steps to Reproduce
Cause 1:
1. CreateArchive ArchiveName=<valid name> EventSourceArn='arn:aws:events:<region>:<account>:event-bus:<bus>' (a colon where the ARN pattern requires a '/') — expect 400 ValidationException whose clause quotes the pattern WITH its anchors: "... Member must satisfy regular expression pattern: ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$"; observe the same message with ^ and $ stripped.
2. ListReplays EventSourceArn='arn:aws:events:::archive' (no '/' in the resource) — expect the same anchored pattern in the 'eventSourceArn' clause; observe the anchorless form.

Cause 2:
1. ListReplays EventSourceArn=<a value exactly 1600 characters long whose resource portion is not an archive reference EventBridge accepts> — expect 400 ValidationException 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.'; observe 200 with a (empty) Replays listing and no error members at all.
2. Control: the same value padded past 1600 characters is refused by the @length bound on both sides.

Cause 3:
1. StartReplay ReplayName=<valid name> EventSourceArn=<a well-formed archive ARN for an archive that does NOT exist> Destination={Arn: <existing bus ARN>} EventStartTime/EventEndTime=<any> Description='first line\nsecond line' — expect 400 ValidationException "1 validation error detected: Value 'first line\nsecond line' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"; observe 400 ValidationException 'Parameter EventSourceArn is not valid. Reason: Archive <name> does not exist.'
2. UpdateApiDestination Name=<an api-destination that does NOT exist> Description='Forwards order events.\nSecond line.' — expect 400 ValidationException naming the 'description' pattern; observe 400 ResourceNotFoundException "Failed to update the api-destination(s). An api-destination '<name>' does not exist."
3. Repeat step 2 with an api-destination that DOES exist — AWS still refuses the newline description; the emulator accepts and stores it.

Cause 4:
1. StartReplay ReplayName=<valid name> EventSourceArn=<archive ARN for a non-existent archive> Destination={Arn: 'arn:aws:events:<region>:<account>:event-bus/<a bus that does not exist>'} EventStartTime/EventEndTime=<any> — expect 400 ResourceNotFoundException 'Event bus <bus name> does not exist.' (the destination bus is resolved first); observe 400 ValidationException 'Parameter EventSourceArn is not valid. Reason: Archive <archive name> does not exist.'
