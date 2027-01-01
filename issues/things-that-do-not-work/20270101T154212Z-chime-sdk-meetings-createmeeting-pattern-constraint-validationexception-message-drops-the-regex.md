Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-sns-topic-arn-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-sns-topic-arn-pattern chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: a0b8d78df92decbfd52aae9b1b7f7d96c7fca082

# CreateMeeting pattern-constraint ValidationException message drops the regex anchors for notificationsConfiguration.snsTopicArn

> _Note: this issue was identified against the code base at commit `a0b8d78df92decbfd52aae9b1b7f7d96c7fca082`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
Cause 1 of 1: the ValidationException message the emulator renders for a `@pattern` violation on a CreateMeeting input member quotes the regular expression WITHOUT its anchors, so the message text diverges from AWS for every pattern-constrained member, here `NotificationsConfiguration.SnsTopicArn`.

AWS: Smithy model services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json declares CreateMeeting.NotificationsConfiguration -> NotificationsConfiguration$SnsTopicArn with target shape `Arn`, @length(min 1, max 1024) and @pattern("^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$"); CreateMeeting is modelled with BadRequestException (httpError 400). A value that fails that pattern is refused with HTTP 400 and the recorded body carries the standard AWS constraint-validation sentence:

  "<N> validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"

Fixed text of that template: "validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts taken from the request and the model: <N> the count of detected errors, <memberPath> the lowerCamel member path of the offending member as the wire names it (here `notificationsConfiguration.snsTopicArn`), and <pattern> the member's @pattern trait value reproduced VERBATIM, anchors included — i.e. `^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$`.

Emulator: the status (400) and the member path are right, but the rendered pattern has had its leading `^` and trailing `$` stripped. Replay of fixture chime-sdk-meetings-create-meeting-sns-topic-arn-pattern step task#2 shows at $.message:
  expected "1 validation error detected: Value at 'notificationsConfiguration.snsTopicArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$"
  actual   "1 validation error detected: Value at 'notificationsConfiguration.snsTopicArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+"
The same message is produced for the other replayed CreateMeeting fixtures that trip this member's pattern (the cluster's affected steps), so it is the renderer, not one fixture's value.

Why: the error message is a requirement of the API, not decoration. A client that surfaces or logs the message shows an expression that is NOT the constraint the service enforces: the unanchored form `arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+` matches any string merely CONTAINING such a substring, so a user or a tool that re-validates locally against the quoted expression will accept values the service refuses, and test suites or SDK error assertions that compare the message against AWS's text fail against the emulator.

Fix: CreateMeeting's input validation — the shared pattern-constraint message renderer that formats "Member must satisfy regular expression pattern: <pattern>". It must emit the member's @pattern trait string exactly as modelled rather than a normalized/anchor-stripped form (the anchors are presumably dropped because the validator compiles the regex as an implicitly whole-string match and re-renders the compiled body). Because the renderer is shared, every pattern-constrained member of the service is affected, not just snsTopicArn.

Traces: chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#2 (representative); same cluster also at chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#1 and chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#1. Not covered by the open issues 20261229T211115Z-chime-sdk-meetings-tag-rules-diverge-key-charset.md (tag charset/ceiling), 20261230T091016Z-chime-sdk-meetings-mediaplacement-endpoints-are-announced-on-an-authority-the.md (MediaPlacement authority) or 20261230T164033Z-chime-sdk-meetings-createmeeting-over-50-tag-validationexception-message-omits-the.md (over-50-tag message omits the rendered offending value), none of which concerns the rendering of the @pattern expression itself.

## Evidence
Fixture chime-sdk-meetings-create-meeting-sns-topic-arn-pattern, step task#2, operation CreateMeeting (POST /meetings). Status matched (expected 400, got 400); body key $.message diverged.
Expected: "1 validation error detected: Value at 'notificationsConfiguration.snsTopicArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$"
Actual:   "1 validation error detected: Value at 'notificationsConfiguration.snsTopicArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+"
Difference: the quoted regular expression lost its `^` anchor and its `$` anchor. Smithy: NotificationsConfiguration$SnsTopicArn -> Arn, @pattern "^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$", @length(1,1024); error BadRequestException (400).
Affected steps in the same cluster (affected_count 3): chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#2, chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#1, chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#1.

## Steps to Reproduce
1. Boot the emulator from this checkout and POST /meetings (CreateMeeting) with a valid ClientRequestToken, MediaRegion and ExternalMeetingId, plus NotificationsConfiguration.SnsTopicArn set to a value that violates ^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$ (for example a value not beginning with "arn", or containing a character outside the class).
2. Observe the 400 BadRequestException response body's `message` field.
3. Expected (AWS): the message quotes the member's modelled pattern verbatim, anchors included — "... Member must satisfy regular expression pattern: ^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$".
4. Actual: the message quotes "... Member must satisfy regular expression pattern: arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+" — both anchors stripped.
5. Equivalently: replay_wire_corpus() and inspect fixture chime-sdk-meetings-create-meeting-sns-topic-arn-pattern step task#2.
