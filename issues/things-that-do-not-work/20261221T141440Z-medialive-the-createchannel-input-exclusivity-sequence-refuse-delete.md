Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive.second-channel-on-an-attached-input-rejected
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 76cf58585e9d4672a9cc9a12003f53b3f830360c

# medialive: the CreateChannel input-exclusivity sequence (refuse → delete → release → recreate on one URL_PULL input) never terminates — every bounded poll spins until the check is killed

> _Note: this issue was identified against the code base at commit `76cf58585e9d4672a9cc9a12003f53b3f830360c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
This bundle has 1 cause.

Bookkeeping: the replay report did NOT mark this check ALREADY FILED and did NOT mark it OWNED by any open issue, so no open issue carries its replay key. Open issues 20261221T125646Z-medialive-createchannel-input-exclusivity-sequence-never-terminates-refuse-then.md, 20261221T063312Z-medialive-input-exclusivity-sequence-on-one-medialive-input-never.md, 20261221T050518Z-medialive-createchannel-input-exclusivity-sequence-never-settles-refuse-then.md, 20261221T001035Z-medialive-input-exclusivity-sequence-never-converges-refuse-then.md and 20261220T222741Z-medialive-the-attached-input-exclusivity-sequence-never-completes-refuse.md describe the same symptom in prose and name the same check, but none is bound to it by the suite's ownership key, so the check is re-filed here and bound; a fixer should close them together with this one. Open issue 20261103T014723Z-medialive-channel-tombstones-security-group-tags-and-pull.md (which DOES own six other medialive checks in this run) covers deleted-channel bookkeeping as observed from ListChannels/DescribeChannel only and does not cover a sequence that never terminates.

Cause 1 of 1: the create → refuse → delete → input-release → recreate sequence over a single URL_PULL input never reaches a settled end state. No leg of it is answered with either a refusal or a settled value, so the check process is killed at its replay budget with no assertion having failed.

AWS: every leg of this sequence is answered promptly and converges. Smithy: CreateChannel POST /prod/channels, success code 201, modeled client errors ConflictException httpError 409, BadRequestException 400, UnprocessableEntityException 422, ForbiddenException 403, TooManyRequestsException 429. A CreateChannel whose InputAttachments[].InputId names an input a live channel already attaches is refused 409 ConflictException with the message "inputId=<InputId> is already attached" — fixed text "inputId=" and " is already attached", the only variable part being the input id taken verbatim from the request's InputAttachments[].InputId — and it creates nothing: the refused Name does not appear in ListChannels (GET /prod/channels) and DescribeInput.AttachedChannels still names only the first channel. Smithy: DeleteChannel DELETE /prod/channels/{ChannelId}, code 200, output member State -> ChannelState; it carries the channel through DELETING to the terminal DELETED and releases the input. Smithy: DescribeInput GET /prod/inputs/{InputId}, code 200, output members AttachedChannels (jsonName attachedChannels, __listOf__string) and State (InputState); after the delete it reports AttachedChannels [] within a poll or two, after which the identical CreateChannel body that was just refused succeeds with 201 and settles to State IDLE. Recorded behavior only for the timings: the recording shows every read answered on its first or second poll; no leg of this sequence is open-ended.

Emulator: the sequence does not finish. Every poll in the check is bounded (channel settle out of CREATING/UPDATING: 420s deadline at 2s interval; input release to AttachedChannels == []: 120s at 2s; teardown ConflictException retry: 300s at 3s) and the process was still inside one of those loops when the harness killed it — "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion failed and no response was recorded, so at least one leg never reaches the state AWS reaches instead of being answered. Hypothesis (neither the model nor the recording says which leg blocks): either a channel whose DeleteChannel has been accepted still counts as attaching its input, so the identical CreateChannel is refused 409 forever and AttachedChannels never empties, or the channel never leaves CREATING/DELETING so the settle poll never completes.

Why: a client that deletes a channel in order to recreate it on the same input — the normal way an encoder-settings or channel-class change is rolled out — waits indefinitely instead of getting either a 409 ConflictException it can act on or a 201. Control-plane automation (create/replace loops, teardown-then-rebuild scripts, CI fixtures) hangs on a step AWS answers in seconds, and a hang is indistinguishable from a lost request, so a retry can stack a second channel onto the same input.

Fix: the CreateChannel handler's input-exclusivity check together with the channel delete/tombstone state it reads (which channels still count as attaching an input once their DeleteChannel has been accepted), and the channel/input state machine's progression out of CREATING/DELETING into the terminal IDLE/DELETED states that the check's polls and the teardown's ConflictException retry run against. Every leg must settle rather than leaving a bounded poll spinning.

Traces: medialive.second-channel-on-an-attached-input-rejected.

## Evidence
From the replay of simparity-behavioral-aws-v1 against this checkout, service medialive, verdict mismatch (total 75/90 passed; medialive 63/75):

- Check medialive.second-channel-on-an-attached-input-rejected: "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion failed and no response was recorded, so the emulator never produced a settled answer for the leg the process was waiting on.
- Expected: CreateChannel #2 on the already-attached input -> HTTP 409 ConflictException, message "inputId=<input id from the request> is already attached"; the refused Name absent from ListChannels; DescribeInput.AttachedChannels still [<first channel id>]; DeleteChannel on the first channel -> 200 settling State 'DELETED'; DescribeInput -> AttachedChannels []; the identical CreateChannel -> 201 settling State 'IDLE'. Each leg answered within one or two polls, the whole sequence well inside the budget.
- Actual: the process was still inside one of the check's bounded loops at 60s (channel settle, 420s deadline / 2s interval; input release to AttachedChannels == [], 120s / 2s; or the teardown's ConflictException retry, 300s / 3s) and was killed.
- The budget itself is not the constraint: this is the only check in the whole 90-check run that timed out, and 63 of 75 medialive checks passed, including checks that create, settle, delete and re-describe a channel with the same helpers. Every other non-owned failing medialive / medialive__mediapackage / medialive__mediapackagev2 check in this run failed inside the check's own ffmpeg staging step ("Unknown encoder 'libx264'" — the runner's ffmpeg build), not against the emulator, and is deliberately not filed.

Model references used: CreateChannel POST /prod/channels code 201 with ConflictException httpError 409, BadRequestException 400, UnprocessableEntityException 422; DeleteChannel DELETE /prod/channels/{ChannelId} code 200 returning State (ChannelState); DescribeInput GET /prod/inputs/{InputId} code 200 with AttachedChannels (__listOf__string, jsonName attachedChannels) and State (InputState).

Generated channel/input ids, per-run names, hosts, ports and timestamps in the replay output are per-run fillers, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1; the sequence below is its medialive check second-channel-on-an-attached-input-rejected.
2. Create an IAM role trusting medialive.amazonaws.com, then POST /prod/inputs with Type URL_PULL and one Source.
3. POST /prod/channels with ChannelClass SINGLE_PIPELINE, InputAttachments naming that input, one Destination with a single per-pipeline Settings entry and standard HLS EncoderSettings; poll GET /prod/channels/{id} until State is IDLE.
4. POST /prod/channels again with the identical body and a fresh Name -> expect 409 ConflictException "inputId=<input id> is already attached"; the new Name must be absent from GET /prod/channels and GET /prod/inputs/{input id} must still report AttachedChannels [<first channel id>].
5. DELETE /prod/channels/{first channel id} -> expect 200 settling State DELETED, then poll GET /prod/inputs/{input id} until AttachedChannels == [] (expected within seconds).
6. POST /prod/channels with the body refused in step 4 -> expect 201 settling to State IDLE.
7. Observe instead that the sequence never terminates: the process is still inside one of its bounded polls when the 60s check budget expires and is killed, with no assertion failure and no answered leg.
