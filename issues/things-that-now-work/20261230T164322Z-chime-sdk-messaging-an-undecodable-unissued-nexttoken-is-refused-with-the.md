Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-messaging.list-channel-bans-unissued-next-token-rejected chime-sdk-messaging.list-channel-flows-unissued-next-token-rejected chime-sdk-messaging.list-sub-channels-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging.list-channel-bans-unissued-next-token-rejected|run#20|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.list-channel-flows-unissued-next-token-rejected|run#10|AssertionError|assert got == (
Issue-Key: chime-sdk-messaging.list-sub-channels-unissued-next-token-rejected|run#20|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: d5fd57dfc3899c9915771136bec489846b989615

# An undecodable/unissued NextToken is refused with the wrong detail clause — 'invalid payload (no encryption schema version)' instead of AWS's 'decoding error; possible tampering detected' — on ListChannelBans, ListChannelFlows and ListSubChannels

> _Note: this issue was identified against the code base at commit `d5fd57dfc3899c9915771136bec489846b989615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannelBans

## Description
One root cause in the chime-sdk-messaging emulator, surfaced by three behavioral checks over three different paginated listings.

=== Cause 1 of 1: the pagination-token DECODE-failure refusal carries the wrong message detail ===
Failing checks: chime-sdk-messaging.list-channel-bans-unissued-next-token-rejected, chime-sdk-messaging.list-channel-flows-unissued-next-token-rejected, chime-sdk-messaging.list-sub-channels-unissued-next-token-rejected

AWS: recorded behavior only for the wording. Smithy (services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice): ListChannelBans (GET /channels/{ChannelArn}/bans), ListChannelFlows (GET /channel-flows) and ListSubChannels (GET /channels/{ChannelArn}/subchannels) each bind member NextToken (target NextToken, httpQuery 'next-token', @length 0..2048, pattern '.*', @sensitive) and are @paginated with inputToken/outputToken=NextToken, pageSize=MaxResults; each declares errors BadRequestException(400), ForbiddenException(403), UnauthorizedClientException(401), ThrottledClientException(429), ServiceFailureException(500), ServiceUnavailableException(503) — the model does NOT declare the code AWS actually returns here. The recordings show that when the NextToken value cannot be decoded at all — it was never issued by the service, i.e. it does not parse as a service-minted continuation token — AWS refuses with HTTP 400, error code `ValidationException`, message:
  `Pagination token exception in operation '<OperationName>': decoding error; possible tampering detected`
Fixed text: `Pagination token exception in operation '` + `': decoding error; possible tampering detected`. The single variable part is <OperationName> — the name of the operation the token was presented to, taken from the request (the recordings show `ListChannelBans`, `ListChannelFlows` and `ListSubChannels` respectively). The token value itself, the ARNs, the bearer and the channel name do NOT appear in the message (the token is @sensitive).

Note this is a DIFFERENT error class from the cross-view mismatch already filed as Cause 1 of open issue 20261229T161332Z-chime-sdk-messaging-3-net-new-causes-cross.md. That one is a token that DOES decode but was minted for another view, where AWS says `... : filter parameters changed in the request`; here the token does not decode at all and AWS says `... : decoding error; possible tampering detected`. The two clauses are distinct and neither issue closes the other: the fix for that issue (emitting ValidationException for a view mismatch) leaves this detail wrong, and these three checks assert only the undecodable path.

Emulator: all three listings answer the forged token (`unissued-` + 32 zeroes) with code `ValidationException` — correct — but the message `Pagination token exception in operation '<OperationName>': invalid payload (no encryption schema version)`. The operation name is interpolated correctly and the surrounding assertions pass: the MaxResults=1 first page carries a usable NextToken, and after the refusal that issued token still resumes its own view to completion with NextToken absent on the last page and the full item set intact. Only the trailing detail clause of the message diverges — the emulator reports its own internal token-envelope reason (a missing encryption schema version) rather than AWS's decode/tampering sentence.

Why: the error message is part of the contract a client reads and asserts on. A caller handed 'invalid payload (no encryption schema version)' is told about a token-envelope encoding detail that does not exist on AWS, and cannot match the message AWS documents for a tampered or stale token, so message-matching code, log-based alarms and test assertions that key on the recorded sentence all break. It also leaks an emulator-internal implementation concept (an encryption schema version on the pagination envelope) into a client-visible message.

Fix: the crate's shared pagination-token decoding helper — the single refusal raised when a NextToken fails to decode — must carry AWS's detail clause `decoding error; possible tampering detected`, parameterized only by the operation name, instead of reporting the envelope-parse reason it derived internally. The three listing handlers (list_channel_bans, list_channel_flows, list_sub_channels) route through that helper and need no per-operation wording of their own; the error serializer already emits ValidationException/400 correctly for this path.

Traces: chime-sdk-messaging.list-channel-bans-unissued-next-token-rejected, chime-sdk-messaging.list-channel-flows-unissued-next-token-rejected, chime-sdk-messaging.list-sub-channels-unissued-next-token-rejected.

## Evidence
Three checks, same shape, same HTTP status (400) and same error code (ValidationException) on both sides; only the message's detail clause diverges.

ListChannelBans — NextToken='unissued-00000000000000000000000000000000' on GET /channels/{ChannelArn}/bans?max-results=1:
  Expected: ('ValidationException', "Pagination token exception in operation 'ListChannelBans': decoding error; possible tampering detected")
  Actual:   ('ValidationException', "Pagination token exception in operation 'ListChannelBans': invalid payload (no encryption schema version)")

ListChannelFlows — same forged token on GET /channel-flows?app-instance-arn=<ai>&max-results=1:
  Expected: ('ValidationException', "Pagination token exception in operation 'ListChannelFlows': decoding error; possible tampering detected")
  Actual:   ('ValidationException', "Pagination token exception in operation 'ListChannelFlows': invalid payload (no encryption schema version)")

ListSubChannels — same forged token on GET /channels/{ChannelArn}/subchannels?max-results=1:
  Expected: ('ValidationException', "Pagination token exception in operation 'ListSubChannels': decoding error; possible tampering detected")
  Actual:   ('ValidationException', "Pagination token exception in operation 'ListSubChannels': invalid payload (no encryption schema version)")

Message anatomy: fixed text is `Pagination token exception in operation '` and `': decoding error; possible tampering detected`; the only interpolated value is the operation name, taken from the request. No token value, ARN, bearer or resource name appears.

In all three the pagination assertions around the refusal pass on the emulator: the first MaxResults=1 page holds exactly one entry and a non-empty NextToken, and re-presenting that issued token after the refusal returns the remaining entry with no further NextToken, so the listing state is unaffected and the sole divergence is the refusal's message text.

## Steps to Reproduce
Shown for ListChannelBans; the other two are the same pattern on their own listing.
1. Via chime-sdk-identity create an AppInstance and three app-instance users (a moderator and two members).
2. CreateChannel (Mode=RESTRICTED, Privacy=PRIVATE, ChimeBearer=moderator), then CreateChannelBan for both members so the channel holds two bans.
3. GET /channels/{ChannelArn}/bans?max-results=1 with header x-amz-chime-bearer: <moderator> — observe one entry and a non-empty NextToken.
4. GET /channels/{ChannelArn}/bans?max-results=1&next-token=unissued-00000000000000000000000000000000 with the same bearer.
   Expected: HTTP 400, code ValidationException, message "Pagination token exception in operation 'ListChannelBans': decoding error; possible tampering detected".
   Actual:   HTTP 400, code ValidationException, message "Pagination token exception in operation 'ListChannelBans': invalid payload (no encryption schema version)".
5. Re-present the token from step 3 and confirm the listing still resumes correctly (it does on the emulator).
Variants:
  - ListChannelFlows: create an AppInstance and two channel flows, GET /channel-flows?app-instance-arn=<ai>&max-results=1, then repeat with the same forged next-token; expect the message with operation name 'ListChannelFlows'.
  - ListSubChannels: create an elastic channel with at least two sub-channels, GET /channels/{ChannelArn}/subchannels?max-results=1 as the bearer, then repeat with the same forged next-token; expect the message with operation name 'ListSubChannels'.
