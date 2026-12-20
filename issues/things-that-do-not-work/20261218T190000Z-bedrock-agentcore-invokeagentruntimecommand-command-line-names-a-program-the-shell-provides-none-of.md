Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->2xx|$.__wire_eventstream__[*].keys[*]
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.accept-past-max
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.both-at-max
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.content-type-past-max
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore

# InvokeAgentRuntimeCommand: the recorded command line names a program the in-process shell provides none of, so the invocation streams a diagnostic and leaves no file behind

> _Filed as the residue of
> `issues/things-that-now-work/20261217T033722Z-bedrock-agentcore-invokeagentruntimecommand-refuses-media-types-at-and-past-the.md`,
> whose first cause (the refusal of a media type outside the modelled 256-character bound) is
> fixed and whose four remaining replay keys are the ones listed above. The capability the
> read-back needs — one filesystem per runtime session, shared by its commands and by the
> invocations delivered to its agent — was built with that fix and is covered end to end by
> `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/runtime_session_filesystem.rs`._

## Operation
InvokeAgentRuntimeCommand

## Description

Cause 1 of 2: the served command invocation streams one increment the recorded one does not.

  AWS: Smithy: `InvokeAgentRuntimeCommand`'s output `stream` is the `@streaming`
  `InvokeAgentRuntimeCommandStreamOutput`, whose `chunk` carries `contentStart`,
  `contentDelta` and `contentStop`. Recorded behavior: for each of the three boundary
  invocations of this fixture the chunk events are exactly `contentStart` and `contentStop` —
  the command the probe sent wrote nothing on either stream and ended in the container it was
  sent to.
  Emulator: HTTP 200 with the same headers, but the chunk events are `contentDelta`,
  `contentStart`, `contentStop`: the command line runs in the one bounded in-process POSIX
  shell this workspace drives (`service_common::posix_shell_session`), that shell provides no
  program for one of the words the recorded line names, and the diagnostic it writes to
  standard error travels as an increment.
  Why: a client reading the stream of a command the runtime really performed sees an
  increment the runtime never produced, and the command itself did not run — so the work the
  caller asked for did not happen (cause 2 below is what that costs).
  Fix: the command plane's execution environment
  (`src/state/agent_runtime_commands.rs`) — a command of an agent runtime deployed from a
  managed `PYTHON_3_x` runtime runs in that runtime's container, so the programs that
  container provides (its interpreter among them) are programs the command can run. The event
  order and the emission rule are already correct and are pinned by
  `tests/all/agent_runtime_commands.rs`: `contentStart` opens the stream and an increment is
  emitted only for a stream the command really wrote to. Suppressing the increment would hide
  the unrun command rather than fix it.
  Traces: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length#task#7
  (cluster also covers #task#8 and #task#9).

Cause 2 of 2: the follow-up `InvokeAgentRuntime` read-back reports none of the marks the
command run should have left.

  AWS: Smithy: `InvokeAgentRuntime` (200, streaming payload). Recorded behavior: the probe
  agent answers with a `marks` map holding one entry per boundary case the runtime was
  invoked with — the case name as the key and the media-type length observed for it as the
  value, each ending in a newline.
  Emulator: HTTP 200, and all three marks are absent from the body.
  Why: follows from cause 1 — the command that records a mark does not run, so there is
  nothing in the session's filesystem for the agent to report. The session filesystem itself
  now works: a file a command of a session writes is a file the agent reads when it is next
  invoked there, and a file the agent writes is one a later command finds.
  Fix: cause 1. Nothing further is known to be missing on the read-back path.
  Traces: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length#task#10.

## Evidence

task#7 (and #task#8, #task#9): expected the chunk keys `['contentStart','contentStop']`; got
`['contentDelta','contentStart','contentStop']`. Replaying with the increments suppressed
turns both `InvokeAgentRuntimeCommand` keys of this fixture to `fixed` and leaves only the
three `$.marks.*` keys, so the extra increment is the whole difference of those steps.

task#10: expected `$.marks['both-at-max']`, `$.marks['content-type-past-max']` and
`$.marks['accept-past-max']`; all three absent.

## Steps to Reproduce

1. Replay fixture `bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length`.
2. Step task#7 sends a command invocation with a 256-character media type: compare the chunk
   events of the first (and only) chunk group.
3. Step task#10 reads the agent's `marks` map back with `InvokeAgentRuntime` and compares it
   with the recording.
4. The recorded command line is withheld by the replay, so which program the shell has to
   provide is to be read off the fixture itself.
