Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive.second-channel-on-an-attached-input-rejected
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 7651affc493a0ff7977e58c4afc723d8076b6af4

# medialive input-exclusivity sequence never converges: refuse-then-delete-then-recreate a channel on one input outlives the check budget with no answered step

> _Note: this issue was identified against the code base at commit `7651affc493a0ff7977e58c4afc723d8076b6af4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
This bundle has 1 cause. (Open issue 20261220T222741Z-medialive-the-attached-input-exclusivity-sequence-never-completes-refuse.md describes the same symptom but was not marked as owning this check's replay key, so this check is re-filed here and bound to it; open issue 20261103T014723Z-medialive-channel-tombstones-security-group-tags-and-pull.md reports the deleted-channel bookkeeping from the ListChannels side only and does not cover a sequence that never terminates.)

Cause 1 of 1 — the create/refuse/delete/recreate sequence on a single input never reaches a settled end state, so the check is killed at its 60s budget with no assertion and no answered step.
AWS: every leg of this sequence is answered promptly and converges. CreateChannel (Smithy: POST /prod/channels, code 201; errors include ConflictException httpError 409, BadRequestException 400, UnprocessableEntityException 422) on an input another live channel already attaches is refused 409 ConflictException with the message "inputId=<the InputAttachments[].InputId value the request supplied> is already attached" — fixed text "inputId=" and " is already attached", the variable part being the input id taken from the request — and creates nothing (the refused Name does not appear in ListChannels, and DescribeInput.AttachedChannels still names only the first channel). DeleteChannel (Smithy: DELETE /prod/channels/{ChannelId}, code 200, output member State -> ChannelState) then moves the first channel through DELETING to the terminal DELETED and RELEASES the input: DescribeInput (Smithy: GET /prod/inputs/{InputId}, code 200, member AttachedChannels jsonName attachedChannels, State -> InputState) reports AttachedChannels [] within a poll or two, and the identical CreateChannel that was just refused then succeeds with 201 and settles State IDLE. Recorded behavior only for the timings: the recording shows each read answered on its first or second poll; nothing in this sequence is open-ended.
Emulator: the sequence does not finish. Every poll in the check is bounded (channel settle 420s at 2s, input release 120s at 2s, teardown ConflictException retry 300s at 3s) and the process was still inside one of those loops when the harness killed it at 60s — so at least one leg never reaches the state AWS reaches rather than being answered. Because the process was killed instead of failing an assertion, the emulator produced neither a refusal nor a settled value for the blocking leg. Hypothesis (neither the model nor the recording states which leg blocks): the post-delete input-release / recreate leg, i.e. whether a channel whose delete has been accepted still counts as attaching its input.
Why: a client that deletes a channel in order to re-create it on the same input — the normal way an encoder-settings or channel-class change is rolled out — waits indefinitely instead of receiving either a 409 it can act on or a 201. Control-plane automation (create/replace loops, teardown-then-rebuild scripts, CI fixtures) hangs on a step AWS answers in seconds, and a hang is indistinguishable from a lost request, so a retry can stack a second channel onto the same input.
Fix: the CreateChannel handler's input-exclusivity check together with the channel delete/tombstone bookkeeping it reads (which channels still count as attaching an input once their delete has been accepted) and the DeleteChannel/DeleteInput refusal conditions the teardown retries against — every leg must reach a settled state rather than leaving a bounded poll spinning.
Traces: medialive.second-channel-on-an-attached-input-rejected.

## Evidence
From the replay of simparity-behavioral-aws-v1 against this checkout, service medialive, verdict mismatch:

- Check medialive.second-channel-on-an-attached-input-rejected: "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion failed and no response was recorded, so the emulator never produced a settled answer for the leg the process was waiting on.
- Expected: CreateChannel #2 on the already-attached input -> 409 ConflictException "inputId=<input id> is already attached", the refused Name absent from ListChannels, DescribeInput.AttachedChannels still [<first channel id>]; DeleteChannel on the first channel -> 200 settling State 'DELETED'; DescribeInput -> AttachedChannels []; the identical CreateChannel -> 201 settling State 'IDLE'. Each leg answered within one or two polls, the whole sequence well inside the budget.
- Actual: the process was still inside one of the check's bounded loops at 60s (channel settle, deadline 420s/2s interval; input release, 120s/2s; or the teardown's ConflictException retry, 300s/3s) and was killed.
- The budget itself is not the constraint: 63 of 75 medialive checks in this same run completed inside it, including ones that create, settle, delete and re-describe a channel with the same helpers, and this is the only check in the whole suite that timed out.

Model references used: CreateChannel POST /prod/channels code 201 with ConflictException httpError 409 modeled; DeleteChannel DELETE /prod/channels/{ChannelId} code 200 returning State (ChannelState); DescribeInput GET /prod/inputs/{InputId} code 200 with AttachedChannels (__listOf__string, jsonName attachedChannels) and State (InputState).

Hosts, ports, generated channel/input ids, per-run names and timestamps in the replay output are per-run fillers, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1; the sequence below is its medialive check second-channel-on-an-attached-input-rejected.
2. Create an IAM role trusting medialive.amazonaws.com, then POST /prod/inputs with Type URL_PULL and one Source.
3. POST /prod/channels with ChannelClass SINGLE_PIPELINE, InputAttachments naming that input, one Destination with a per-pipeline Settings entry and standard HLS EncoderSettings; poll GET /prod/channels/{id} until State IDLE.
4. POST /prod/channels again with the identical body and a fresh Name -> expect 409 ConflictException "inputId=<input id> is already attached"; the new Name must be absent from GET /prod/channels and GET /prod/inputs/{input id} must still report AttachedChannels [<first channel id>].
5. DELETE /prod/channels/{first channel id} -> expect 200 settling State DELETED, then poll GET /prod/inputs/{input id} until AttachedChannels == [] (expected within seconds).
6. POST /prod/channels with the body refused in step 4 -> expect 201 settling to State IDLE.
7. Observe instead that the sequence never terminates: the process is still polling when the 60s check budget expires and is killed, with no assertion failure and no answered leg to show for it.
