Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Commit: a1a1ec488a17b6e29057317d4bee1f9fe3be4108

# The attached-input exclusivity sequence never completes: refuse-then-delete-then-recreate a channel on the same input hangs past the suite budget

> _Note: this issue was identified against the code base at commit `a1a1ec488a17b6e29057317d4bee1f9fe3be4108`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
MediaLive's input-exclusivity sequence (create a channel on an input, have the second create on the same input refused, delete the first channel and create the identical channel again) does not converge against the emulator: the check that walks it is the only behavioral check in the whole suite whose process outlives the 60s budget and is killed, while every other medialive check (including ones that create, settle, delete and re-describe a channel) finishes inside it. This bundle has 1 cause.

Cause 1 of 1 - the refuse/delete/recreate sequence on one input never reaches a settled end state.
AWS: the sequence is fully convergent and each step is answered promptly. CreateChannel (Smithy: POST /prod/channels, code 201, errors include ConflictException httpError 409) on an input another channel already attaches is refused 409 ConflictException with the message "inputId=<the InputAttachments[].InputId the request supplied> is already attached" (fixed text: "inputId=" and " is already attached"; variable: the input id taken from the request), creating nothing. DeleteChannel (Smithy: DELETE /prod/channels/{ChannelId}, code 200) then moves the first channel through DELETING to the terminal DELETED, which RELEASES the input: DescribeInput (Smithy: GET /prod/inputs/{InputId}, code 200, member AttachedChannels jsonName attachedChannels) reports AttachedChannels [] and State DETACHED within seconds, and the identical CreateChannel that was refused a moment earlier now succeeds (201) and settles IDLE. Every one of those reads answers on the first or second poll; nothing in the sequence is open-ended.
Emulator: the sequence does not finish. The check's body polls are each bounded (channel settle 420s, input release 120s) and its teardown retries a ConflictException-refused delete for up to 300s, and the process was still inside one of those loops when the harness killed it at 60s - so at least one step of this sequence never reaches the state AWS reaches, instead of being answered. Because the process was killed rather than failing an assertion, the emulator produced no refusal and no settled value for the failing step at all. Hypothesis (neither the model nor the recording states which step): the non-converging step is the post-delete recreate / input-release leg, i.e. the same deleted-channel bookkeeping that open issue 20261103T014723Z-medialive-channel-tombstones-security-group-tags-and-pull.md already reports from the listing side (a DELETED channel stays in ListChannels and a re-delete 404s); that issue does not carry this check's replay key and does not cover a sequence that never terminates.
Why: a client that deletes a channel in order to re-create it on the same input - the normal way a configuration change on a channel class or an encoder setting is rolled out - waits forever instead of getting either a 409 it can act on or a 201. Control-plane automation (Terraform-style create/replace loops, teardown-then-rebuild scripts, CI fixtures) hangs on a step AWS answers in seconds, and a timeout is indistinguishable from a lost request, so retries pile a second channel onto the same input.
Fix: the CreateChannel handler's input-exclusivity check together with the channel delete/tombstone bookkeeping it reads (which channels count as attaching an input once their delete has been accepted) and the DeleteChannel/DeleteInput refusal conditions the teardown retries on - the sequence must reach a settled state for each step rather than leaving a bounded poll spinning.
Traces: medialive.second-channel-on-an-attached-input-rejected.

## Evidence
From the replay of simparity-behavioral-aws-v1 against this checkout, service medialive, verdict mismatch:

- Check medialive.second-channel-on-an-attached-input-rejected: "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion failed and no response was recorded, so the emulator never produced a settled answer for the step the process was waiting on.
- Expected: CreateChannel #2 on the already-attached input -> 409 ConflictException "inputId=<input id> is already attached" with no channel created and DescribeInput.AttachedChannels still naming only the first channel; DeleteChannel on the first channel -> 200 settling State DELETED; DescribeInput -> AttachedChannels [] / State DETACHED; the identical CreateChannel -> 201 settling State IDLE. Each step answered within one or two polls, total well under the budget.
- Actual: the process was still inside one of the check's bounded loops at 60s - the channel-settle poll (deadline 420s, 2s interval), the input-release poll (deadline 120s, 2s interval) or the teardown's ConflictException retry (deadline 300s, 3s interval) - and was killed. Every other medialive check in this run, including medialive.deleting-the-channel-detaches-its-input which creates, settles, deletes and re-describes a channel with the same helpers, completed inside the same 60s budget, so the budget itself is not the constraint; the emulator's own transient-state span is 500ms (services/service-com-amazonaws-medialive-medialive/src/state.rs, TRANSIENT_STATE_SPAN), so no modelled settle time accounts for the hang.

Model references used: CreateChannel POST /prod/channels code 201 with ConflictException httpError 409 modeled; DeleteChannel DELETE /prod/channels/{ChannelId} code 200 returning State (ChannelState); DescribeInput GET /prod/inputs/{InputId} code 200 with AttachedChannels (__listOf__string, jsonName attachedChannels) and State (InputState). Hosts, generated channel/input ids and per-run names in the replay are fillers, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1; the step below is its medialive check second-channel-on-an-attached-input-rejected.
2. Create an IAM role trusting medialive.amazonaws.com and a URL_PULL input (POST /prod/inputs, Type URL_PULL, one Source).
3. POST /prod/channels with ChannelClass SINGLE_PIPELINE, InputAttachments naming that input, one Destination with one per-pipeline Settings entry and the standard HLS EncoderSettings; poll DescribeChannel until State IDLE.
4. POST /prod/channels again with the identical body and a new Name -> expect 409 ConflictException "inputId=<input id> is already attached", the new name absent from ListChannels and DescribeInput.AttachedChannels still [<first channel id>].
5. DELETE /prod/channels/{first channel id} -> expect 200 settling State DELETED; then poll GET /prod/inputs/{input id} until AttachedChannels == [] (expected within seconds).
6. POST /prod/channels with the body that was refused in step 4 -> expect 201 and State settling to IDLE.
7. Observe instead that the sequence does not terminate: the process is still polling when the 60s check budget expires and is killed, with no assertion failure and no answered step to show for it.
