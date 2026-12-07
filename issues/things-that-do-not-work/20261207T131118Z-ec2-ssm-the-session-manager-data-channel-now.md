Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.session-data-channel-carries-shell-input-and-its-output-in-sequence ec2__ssm.session-data-channel-refuses-another-sessions-token ec2__ssm.shell-exit-closes-the-session-data-channel-and-terminates-the-session ec2__ssm.terminated-session-token-opens-a-data-channel-with-no-shell-output
Issue-Key: ec2__ssm.session-data-channel-carries-shell-input-and-its-output-in-sequence|until#5|AssertionError|assert predicate(self), (
Issue-Key: ec2__ssm.session-data-channel-refuses-another-sessions-token|run#8|AssertionError|assert foreign.close_frame == (1003, "Token has invalid schema version: 258"), (
Issue-Key: ec2__ssm.shell-exit-closes-the-session-data-channel-and-terminates-the-session|until#7|AssertionError|assert predicate(self), (
Issue-Key: ec2__ssm.terminated-session-token-opens-a-data-channel-with-no-shell-output|until#7|AssertionError|assert predicate(self), (
Issue-Commit: 89a516e0f78a46892dcfff48ff8ae78605e53636

# ec2__ssm: the Session Manager data channel now upgrades but carries no shell — the agent handshake is emitted as terminal output, the prompt is a root '# ', and a foreign session's token is never refused (2 causes)

> _Note: this issue was identified against the code base at commit `89a516e0f78a46892dcfff48ff8ae78605e53636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
2 net-new root causes, grounded in the four failing checks the suite lists under `### ec2__ssm` with the GROUP `session-data-channel` that are marked neither ALREADY FILED nor OWNED. Related OPEN issue that does NOT carry these checks' replay keys for this run and therefore does not cover them (a fixer should dedupe against it): 20261117T140330Z-ec2-ssm-the-session-manager-data-channel-is.md — it names the same four checks but its keys are `__init__#N|WebSocketBadStatusException` at the HTTP upgrade (handshake answered 404 UnknownService). The upgrade now completes and binary agent frames arrive, so the failures below are past that issue's failure point and are new behavior.

=== Cause 1 of 2: the data channel completes its upgrade but never establishes a shell — the agent handshake request is delivered as terminal output and the only prompt served is a root '# ' ===
AWS: Smithy com.amazonaws.ssm#StartSession returns only SessionId, TokenValue and StreamUrl (length 0-300 for TokenValue; StreamUrl is a wss:// endpoint); the data-channel framing itself is not modelled, so this is recorded behavior only. On AWS, after the client sends the open-data-channel JSON, the agent's first frames are the HANDSHAKE exchange: a frame whose payload is a HandshakeRequest listing RequestedClientActions (ActionType SessionType, ActionParameters SessionType Standard_Stream) which the CLIENT must answer with a handshake response, followed by a handshake-complete frame. Only after that does the shell's own output begin, and the Session Manager default shell runs as the non-root `ssm-user`, so the first shell output a client renders is a prompt ending in `$` (an `sh-<ver>$ ` form). The checks then write `echo $((6*7))-<marker>` as input_stream_data and expect `42-<marker>` back on the channel in sequence, and expect shell exit to close the channel and terminate the session.
Emulator: exactly two `output_stream_data` frames arrive and the channel's decoded text is the handshake JSON followed by a root prompt: `{"AgentVersion":"aws-emulator","RequestedClientActions":[{"ActionType":"SessionType","ActionParameters":{"SessionType":"Standard_Stream"}}]}# `. Two divergences in one stream: the handshake request is emitted as ordinary terminal output (it lands in the user-visible output stream instead of being a handshake frame the client answers), and the prompt served is the root `# ` prompt, never a `$`-terminated ssm-user prompt. Nothing further is ever sent (close frame stays None), so all three shell checks fail waiting for `a shell prompt on the channel` / `a shell prompt before terminate`.
Why: a Session Manager client (session-manager-plugin or any client speaking the data channel) sees the agent's handshake JSON printed into the operator's terminal, never completes the handshake, and can therefore never run a command, read its output, observe shell exit closing the channel, or observe that a terminated session produces no output. The whole interactive data plane is unusable even though the socket now opens.
Fix: the session data-channel handler in the ssm service crate — type the handshake frames as the handshake exchange (not terminal output), complete the handshake, then attach the channel to the target's shell running as the non-root session user and stream its real output (prompt, echoed input, command output) as output_stream_data frames, closing the channel when the shell exits and terminating the session.
Traces: ec2__ssm.session-data-channel-carries-shell-input-and-its-output-in-sequence, ec2__ssm.shell-exit-closes-the-session-data-channel-and-terminates-the-session, ec2__ssm.terminated-session-token-opens-a-data-channel-with-no-shell-output.

=== Cause 2 of 2: a data channel opened with another session's TokenValue is left open instead of being closed ===
AWS: recorded behavior only (the channel protocol is not in the Smithy model). Presenting, in the open-data-channel message, a TokenValue that does not belong to the session whose StreamUrl is being dialled makes the service refuse ON THE CHANNEL: it sends a WebSocket close frame with close code 1003 (unsupported data) and the reason `Token has invalid schema version: 258`. Fixed text of that message is `Token has invalid schema version: `; its variable part is the schema version the service parsed out of the presented token. The refusal happens after the upgrade, not at the HTTP handshake.
Emulator: no close frame is sent at all — the check reads the close frame as `(None, '')`, i.e. the socket stays open and the foreign token is effectively accepted on that channel.
Why: session tokens are not scoped to their session. Any holder of some other session's TokenValue can open a data channel that should be refused, and a client that distinguishes 'wrong token' from 'channel dropped' by reading the close code and reason gets neither.
Fix: the token validation on the data-channel open path in the ssm service crate — validate the open-data-channel TokenValue against the session named by the StreamUrl and, when it does not match, close the WebSocket with code 1003 and AWS's reason text instead of leaving the channel open.
Traces: ec2__ssm.session-data-channel-refuses-another-sessions-token.

## Evidence
Suite: service heading `### ec2__ssm`, 53/82 (65%), 29 failed; 25 of those are OWNED/ALREADY FILED, the 4 `session-data-channel` ones below are not.

Cause 1 — three checks fail with the same channel state:
Expected (AWS): the handshake frames are the handshake exchange, then the shell's first output is a prompt ending in `$`; writing `echo $((6*7))-<marker>` on the channel returns `42-<marker>` in sequence; shell exit closes the channel and terminates the session; a terminated session's token yields no shell output.
Actual (mismatch): `AssertionError: a shell prompt on the channel never happened; close frame None, message types ['output_stream_data', 'output_stream_data'], output '{"AgentVersion":"aws-emulator","RequestedClientActions":[{"ActionType":"SessionType","ActionParameters":{"SessionType":"Standard_Stream"}}]}# '` (identical in ec2__ssm.shell-exit-… and, as `a shell prompt before terminate never happened`, in ec2__ssm.terminated-session-token-…). The per-run instance ids and the marker are not requirements; the requirements are that the handshake is a handshake frame and that the stream carries a `$`-terminated shell prompt and the command's output.

Cause 2 — ec2__ssm.session-data-channel-refuses-another-sessions-token:
Expected (AWS): the channel is closed with `(1003, 'Token has invalid schema version: 258')`.
Actual (mismatch): `AssertionError: close frame mismatch: (None, '')` — no close frame, channel left open.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Launch an EC2 instance whose instance profile carries arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore and wait until Systems Manager reports it Online.
3. Call ssm StartSession for that instance; read SessionId, TokenValue and StreamUrl.
4. Open a WebSocket to StreamUrl (the upgrade now succeeds) and send the open-data-channel JSON {"MessageSchemaVersion":"1.0","RequestId":<uuid>,"TokenValue":<the TokenValue>,"ClientId":<uuid>,"ClientVersion":"1.2.0.0"}.
5. Cause 1: decode the agent frames. Observe two output_stream_data frames whose concatenated text is the handshake JSON followed by `# `, and no further frame; AWS instead sends the handshake request as a handshake frame and then the shell's `$`-terminated prompt, and answers `echo $((6*7))-<marker>` with `42-<marker>`. Exit the shell and observe no channel close and no session termination.
6. Cause 2: start a SECOND session, then open a data channel to the FIRST session's StreamUrl presenting the SECOND session's TokenValue. Observe the socket stays open with no close frame; AWS closes it with code 1003 and reason `Token has invalid schema version: <parsed version>`.
7. Re-replay the four checks listed in trace_ids.
