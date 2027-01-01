Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected chime-sdk-messaging-search-channels-malformed-fields-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$.Code
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-messaging|DescribeChannelMembershipForAppInstanceUser|4xx->4xx|status
Issue-Key: chime-sdk-messaging|GetMessagingSessionEndpoint|2xx->2xx|$.Endpoint.Url
Issue-Key: chime-sdk-messaging|SearchChannels|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 920ce3abc8d33fbd5cc85508daa927963b0e37ac

# Membership-ARN refusal class, messaging-session endpoint URL and invalid-ARN message diverge on three chime-sdk-messaging operations

> _Note: this issue was identified against the code base at commit `920ce3abc8d33fbd5cc85508daa927963b0e37ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChannelMembershipForAppInstanceUser

## Description
Three net-new causes in the chime-sdk-messaging emulator, surfaced by the wire corpus simparity-wire-aws-v1 (3 divergence clusters, 5 diverging steps out of 411). All three are in this one service; a fixer must close ALL THREE before submitting.

=== Cause 1 of 3: DescribeChannelMembershipForAppInstanceUser refuses a slash-prefixed resource ARN as 400 BadRequestException where AWS refuses it as 403 ForbiddenException ===
Fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected, step task#7.

AWS: Smithy (com.amazonaws.chimesdkmessaging#ChimeMessagingService) models DescribeChannelMembershipForAppInstanceUser as GET /channels/{ChannelArn}?scope=app-instance-user-membership with ChannelArn (@httpLabel), AppInstanceUserArn (@httpQuery "app-instance-user-arn") and ChimeBearer (@httpHeader "x-amz-chime-bearer"), all targeting ChimeArn (@length 5..1600, pattern ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$), and binds BadRequestException(400), ForbiddenException(403), UnauthorizedClientException(401), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503). The model does not say which of those an ARN whose resource part starts with '/' takes (the pattern's trailing [^/] forbids that spelling), so: recorded behavior only for the classification. The recording shows an ARN input whose resource segment begins with a slash refused with HTTP 403, response body Code = "Forbidden", and the x-amzn-errortype header carrying the matching ForbiddenException shape. The general rule: for this operation a slash-prefixed ARN is an AUTHORIZATION refusal (403 / Forbidden), not an input-validation refusal.

Emulator: answers the same request with HTTP 400, body Code = "BadRequest" and header x-amzn-errortype: BadRequestException. Hypothesis: the handler runs the ChimeArn pattern check as generic constraint validation and raises the crate's BadRequestException before the ARN ever reaches the resolution/authorization path that AWS refuses from.

Why: 4xx sub-classes drive different client behavior. A caller that gets 400/BadRequest concludes its request was malformed and surfaces a field-level validation error, while AWS tells it the bearer/credentials are not permitted to read that membership (403/Forbidden); retry wrappers, error-class branching and operator runbooks all take the wrong branch, and a client catching only ForbiddenException on this path sees no error at all where AWS raises one. Note the inverse defect is filed separately for a DIFFERENT operation and a DIFFERENT input shape in open issue 20261230T030553Z-chime-sdk-messaging-listchannelmembershipsforappinstanceuser-classifies-a-malformed-appinstanceuserarn-as-403-forbiddenexception.md (a pattern-SATISFYING ARN naming no Chime resource, on ListChannelMembershipsForAppInstanceUser, where AWS wants 400 and the emulator serves 403); closing that one does not close this, and the two together mean this crate's ARN refusal classification is inverted on both sides.

Fix: DescribeChannelMembershipForAppInstanceUser's handler and its ARN validation in the chime-sdk-messaging crate — a slash-prefixed resource ARN must take the crate's ForbiddenException refusal (HTTP 403, Code "Forbidden", x-amzn-errortype ForbiddenException), not the BadRequestException refusal.

Traces: chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected#task#7.

=== Cause 2 of 3: GetMessagingSessionEndpoint returns a full wss:// URL with scheme and path, on an authority the emulator does not serve, instead of the bare websocket host ===
Fixture chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected, step task#1 (steps task#2 and task#3 of the same fixture diverge identically).

AWS: Smithy models GetMessagingSessionEndpoint as GET /endpoints/messaging-session returning Endpoint -> MessagingSessionEndpoint, whose Url member is documented as "The endpoint to which you establish a websocket connection." The model states no format, so: recorded behavior only. The recording shows Url as a BARE DNS host name with no URI scheme, no port and no path (of the form <node>.<region-token>.ws-messaging.chime.aws); the client composes the websocket URI itself by prefixing wss:// and appending the /connect path and its query. The requirement is the FORM — a host authority only — not any particular host name: the recorded host is a per-environment value and is not itself a requirement.

Emulator: returns HTTP 200 with Endpoint.Url carrying a complete URI including scheme and path ("wss://<host>:<port>/connect" — recorded as wss://127.0.0.1:32861/connect). Two things are wrong independent of the host value: (a) the scheme and the /connect path are embedded in a member AWS fills with a bare host; (b) the announced authority is not the one the emulator is reached on — this replay reached the emulator's data listener on :36067, while the announced port is a different one. Hypothesis for (b): the value is composed from a statically configured websocket host/port rather than from the address the request arrived on.

Why: an SDK or an AWS-compatible client builds its messaging-session URI as wss://{Endpoint.Url}/connect?sessionId=..., so it produces "wss://wss://<host>:<port>/connect/connect?..." — a URI that cannot be parsed or dialed, and the websocket session never opens. Even a client tolerant of the doubled scheme is sent to an authority nothing is listening on, so the connection is refused. The analogous already-open issue 20261230T091016Z-chime-sdk-meetings-mediaplacement-endpoints-are-announced-on-an-authority-the.md is for chime-sdk-meetings MediaPlacement, a different service and a different operation; it does not cover this member.

Fix: GetMessagingSessionEndpoint's handler/response projection in the chime-sdk-messaging crate — Endpoint.Url must be the bare host[:port] authority of the websocket listener this emulator actually serves, derived from the address the request was received on, with no scheme and no path.

Traces: chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected#task#1 (also task#2, task#3).

=== Cause 3 of 3: SearchChannels refuses a malformed Fields value with the generic invalid-ARN sentence instead of AWS's app-instance-user-ARN sentence ===
Fixture chime-sdk-messaging-search-channels-malformed-fields-rejected, step task#8.

AWS: Smithy models SearchChannels as POST /channels?operation=search with required Fields -> SearchFields (@length 1..20) of SearchField{Key: SearchFieldKey (MEMBERS), Values: SearchFieldValues (@length 1..20), Operator: SearchFieldOperator (EQUALS|INCLUDES)}; SearchField.Values is documented as "The values must be AppInstanceUserArns specified as a list of strings." The modeled error for a bad request is BadRequestException(400). The exact sentence is not modeled, so: recorded behavior only for the text. The recording refuses a Fields entry whose Values carry something that is not a valid app-instance-user ARN with HTTP 400 and message:
  An invalid app instance user ARN was supplied for the input parameter.
That message is entirely FIXED text for this error class — it interpolates no ARN, no member name, no index, no account and no region. It is deliberately narrower than the service's generic invalid-ARN sentence, because this member is specified to hold AppInstanceUserArns.

Emulator: answers the same request with the right status (400) and the right error code, but the generic message:
  An invalid ARN was supplied for the input parameter.
Hypothesis: the Fields validation reuses the crate's shared ARN-refusal constructor instead of the app-instance-user-specific one.

Why: a client or test that matches on AWS's message to tell WHICH kind of ARN it got wrong — and Chime's messaging API distinguishes channel, app-instance and app-instance-user ARNs with distinct sentences — sees the generic text and cannot tell the member at fault; assertions on AWS's documented wording fail against the emulator. Note the earlier chime-sdk-messaging message-wording issue 20261229T211250Z-chime-sdk-messaging-validation-refusals-carry-the-wrong.md is RESOLVED and therefore covers nothing here; this operation's sentence is still wrong.

Fix: SearchChannels' input validation in the chime-sdk-messaging crate — the refusal for a Fields[].Values entry that is not a valid app-instance-user ARN must carry AWS's sentence "An invalid app instance user ARN was supplied for the input parameter." under the existing BadRequestException/400 refusal.

Traces: chime-sdk-messaging-search-channels-malformed-fields-rejected#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 40 fixtures replayed, 411 steps, 406 passed, 5 mismatched, 0 blocked, score 98.8%, bootstrap_signal=false. Three divergence clusters, all service=chime-sdk-messaging, none carrying stub_path or owned_by.

Cause 1 — fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected, step task#7, operation DescribeChannelMembershipForAppInstanceUser, verdict mismatch:
  status: expected 403, got 400
  $.Code: value_mismatch (expected 'Forbidden', got 'BadRequest')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')
  Expected (recorded AWS): HTTP 403, Code 'Forbidden', errortype shape ForbiddenException.
  Actual (emulator):       HTTP 400, Code 'BadRequest', x-amzn-errortype 'BadRequestException'.

Cause 2 — fixture chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected, steps task#1, task#2, task#3, operation GetMessagingSessionEndpoint, verdict mismatch (status 200 both sides):
  $.Endpoint.Url: value_mismatch (expected 'node001.ue1.ws-messaging.chime.aws', got 'wss://127.0.0.1:32861/connect')
  Expected form (recorded AWS): a bare host authority, no scheme, no path.
  Actual form (emulator):       'wss://<host>:<port>/connect' — scheme and path embedded, and the announced port differs from the data listener the replay reached (:36067, per the replay's emulator detail "/__admin/health answered 200 and the :36067 data listener accepts"). The recorded host name itself is a per-environment value and is not the requirement; the missing-authority/extra-scheme-and-path form is.

Cause 3 — fixture chime-sdk-messaging-search-channels-malformed-fields-rejected, step task#8, operation SearchChannels, verdict mismatch (status 400 both sides, error code matches):
  $.Message: value_mismatch (expected 'An invalid app instance user ARN was supplied for the input parameter.', got 'An invalid ARN was supplied for the input parameter.')

Model citations used: smithy_query operation=DescribeChannelMembershipForAppInstanceUser,GetMessagingSessionEndpoint,SearchChannels and shape=SearchField,SearchFieldKey,SearchFieldOperator,NetworkType plus doc=MessagingSessionEndpoint.Url, on services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json.

## Steps to Reproduce
Common setup (as the fixtures do): via chime-sdk-identity create an AppInstance and two AppInstanceUsers (a bearer/host and a member), then CreateChannel and CreateChannelMembership in chime-sdk-messaging so a membership exists.

Cause 1 (fixture chime-sdk-messaging-describe-membership-for-user-arn-leading-slash-rejected, step task#7):
1. Call DescribeChannelMembershipForAppInstanceUser — GET /channels/{ChannelArn}?scope=app-instance-user-membership&app-instance-user-arn=<arn> with header x-amz-chime-bearer: <bearer> — passing an ARN whose resource part begins with a slash (i.e. a value the modelled ChimeArn pattern's trailing [^/] forbids).
   Expected: HTTP 403, body Code 'Forbidden', x-amzn-errortype shaped as ForbiddenException.
   Actual:   HTTP 400, body Code 'BadRequest', x-amzn-errortype 'BadRequestException'.

Cause 2 (fixture chime-sdk-messaging-messaging-session-endpoint-network-type-outside-enum-rejected, steps task#1-task#3):
2. Call GetMessagingSessionEndpoint — GET /endpoints/messaging-session (with and without ?network-type=IPV4_ONLY / DUAL_STACK).
   Expected: HTTP 200 with Endpoint.Url a bare host authority (no 'wss://' prefix, no '/connect' suffix), naming a websocket listener this emulator actually serves.
   Actual:   HTTP 200 with Endpoint.Url = 'wss://127.0.0.1:32861/connect' — scheme and path included, port not the one the data listener (:36067) answers on.
3. Compose the session URI the way an SDK does, wss://{Endpoint.Url}/connect?sessionId=..., and observe it is unusable.

Cause 3 (fixture chime-sdk-messaging-search-channels-malformed-fields-rejected, step task#8):
4. Call SearchChannels — POST /channels?operation=search with header x-amz-chime-bearer: <bearer> and body Fields=[{Key: MEMBERS, Operator: EQUALS, Values: [<a string that is not a valid app-instance-user ARN>]}].
   Expected: HTTP 400, BadRequestException, Message 'An invalid app instance user ARN was supplied for the input parameter.'
   Actual:   HTTP 400, BadRequestException, Message 'An invalid ARN was supplied for the input parameter.'
