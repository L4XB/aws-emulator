Issue-Source: fix-review-follow-up
Issue-Severity: LOW
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore

# InvokeAgentRuntime still refuses a media type outside the modelled 256-character bound, where the command invocation of the same runtime serves it

> _Filed as the follow-up the review of
> `issues/things-that-now-work/20261217T033722Z-bedrock-agentcore-invokeagentruntimecommand-refuses-media-types-at-and-past-the.md`
> asked for: that fix serves an over-long media type on `InvokeAgentRuntimeCommand`, and this
> is the sibling operation the same rule covers and which the fix could not reach._

## Operation
InvokeAgentRuntime

## Description

AWS: Smithy (`smithy_query(query="operation", operation="InvokeAgentRuntime")`): `contentType`
is `@httpHeader("Content-Type")` and `accept` is `@httpHeader("Accept")`, both targeting
`MimeType` with `@length` 1..256 — the same two members, with the same bound, that
`InvokeAgentRuntimeCommand` declares. Recorded behavior for the command invocation shows a
request whose `Content-Type` (or `Accept`) is at or past 256 characters SERVED rather than
refused: a media type is the HTTP exchange's own metadata, carried in the header fields HTTP
defines for it, and the service reads it rather than holding it to the model's length.

Emulator: `InvokeAgentRuntimeCommand` now serves such a request (it reads its own request and
states which violations it does not apply). `InvokeAgentRuntime` still answers HTTP 400
`ValidationException`, so the same class of request is answered two different ways on two
operations of one service.

Why: a client whose media type is long — a parameterised vendor type — can send a command to a
runtime and cannot invoke the agent on it, for a reason that is about neither the runtime nor
the payload.

Root cause: the invocation's request is read by the framework's CENTRALIZED walk
(`vendor/smithy-server-runtime/src/operation.rs`, `constraints::validate` before
`Operation::handle`), which refuses before any code of this service runs. The only seam a
service has at that point (`Service::override_refusal`) chooses the WORDS of a refusal and
cannot admit the value, so the fix needs a seam at the walk itself — an "admitted violation"
predicate an operation can carry, the counterpart of
`service_common::event_stream::read_request_admitting` that the hand-authored event-stream
operations now use. That seam lives in the read-only `vendor/` tree.

## Steps to Reproduce

1. Create an agent runtime and deploy code to it.
2. `POST /runtimes/{agentRuntimeArn}/invocations` with a `Content-Type` of 257 characters.
3. Observe HTTP 400 `ValidationException` naming `contentType`; the same request to
   `POST /runtimes/{agentRuntimeArn}/commands` is served with HTTP 200 and the command's event
   stream.
