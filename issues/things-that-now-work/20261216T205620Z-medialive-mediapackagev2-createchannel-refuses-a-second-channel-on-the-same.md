Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive__mediapackagev2.multiview-output-to-a-non-v2-mediapackage-destination-refused
Issue-Key: medialive__mediapackagev2.multiview-output-to-a-non-v2-mediapackage-destination-refused|run#26|AssertionError|assert code == "UnprocessableEntityException", (
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# CreateChannel refuses a second channel on the same MP4_FILE pull input with ConflictException instead of validating MediaPackage V2 output settings against a V1 destination (UnprocessableEntityException)

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: CreateChannel short-circuits on an "input already attached" conflict for a file pull input, so the request that AWS refuses as a MediaPackage-V2/V1 destination mismatch is refused with the wrong status, code and message — and a legitimate second attachment of a pull input is refused at all.
AWS: Smithy: CreateChannel (POST /prod/channels, success code 201) models ConflictException (409) and UnprocessableEntityException (422) among its errors; InputAttachments[].InputId names the input and Destinations[].MediaPackageSettings carries either the V1 form {ChannelId} or the V2 form {ChannelGroup, ChannelName}; MediaPackageOutputSettings.MediaPackageV2DestinationSettings.OutputUsage carries MULTIVIEW_EQUAL_SIZE_VIEW. Recorded behavior: with the SAME MP4_FILE pull input already attached to an accepted channel, a further CreateChannel naming that input is NOT refused as a conflict — AWS refuses it only for the destination mismatch, with HTTP 422, code UnprocessableEntityException and the message "outputGroups[0].outputs[0].outputSettings MediaPackage V2 output settings cannot be used with a MediaPackage V1 destination." (fixed text; the leading path is the request's own output-group/output index path, so the indices come from the request, and the sentence after it is fixed). The positive control in the same recording — the identical request with the destination in the V2 {ChannelGroup, ChannelName} form, reusing that same input — is ACCEPTED with 201 and settles IDLE, which is what shows AWS does not treat the reused pull input as a conflict.
Emulator: the request is refused with code ConflictException and the message 'inputId=1000000 is already attached' (the numeric id is the request's input id filling the template, not part of it). The modeled V2-output-settings-with-a-V1-destination validation never runs, so neither its 422 status, its UnprocessableEntityException code, nor its message is produced.
Why: a client gets the wrong failure class for a malformed multiview channel — a 409 conflict reads as "retry later / detach the input", whereas the 422 UnprocessableEntityException AWS returns reads as "fix the request body", and the message naming outputGroups[0].outputs[0].outputSettings is what tells the client WHICH field to fix. Separately, the spurious attach-exclusivity rule blocks a perfectly legal second channel over the same MP4_FILE pull input, a normal pattern for serving one file source to several channels, so such clients cannot build their channels at all on the emulator.
Fix: the CreateChannel handler's validation — its input-attachment conflict rule must not treat a file/pull input as exclusively attachable (AWS accepts the same input on another channel), and its destination validation must reject MediaPackageOutputSettings.MediaPackageV2DestinationSettings paired with a V1 {ChannelId} MediaPackageSettings destination with 422 UnprocessableEntityException and the message above, before any channel is recorded (the refused channel must not appear in ListChannels and the MediaPackage v2 channel must be left untouched).
Traces: medialive__mediapackagev2.multiview-output-to-a-non-v2-mediapackage-destination-refused.

## Evidence
Check medialive__mediapackagev2.multiview-output-to-a-non-v2-mediapackage-destination-refused:
  Expected (AWS): CreateChannel with Destinations[0].MediaPackageSettings=[{ChannelId: <v2 channel name>}] and OutputSettings.MediaPackageOutputSettings.MediaPackageV2DestinationSettings.OutputUsage=['MULTIVIEW_EQUAL_SIZE_VIEW'] -> HTTP 422, Code 'UnprocessableEntityException', Message 'outputGroups[0].outputs[0].outputSettings MediaPackage V2 output settings cannot be used with a MediaPackage V1 destination.'
  Actual (emulator): AssertionError: CreateChannel of a multiview output to a v1 destination answered 'ConflictException': 'inputId=1000000 is already attached'
  Positive control in the same check (identical request, destination in the V2 {ChannelGroup, ChannelName} form, same input id) was accepted and settled IDLE — so the emulator's conflict is raised only for the second attachment of the same pull input, which AWS permits.

## Steps to Reproduce
1. mediapackagev2.CreateChannelGroup(<group>) then CreateChannel(ChannelGroupName=<group>, ChannelName=<name>, InputType='CMAF').
2. Create an IAM role MediaLive can assume, an empty S3 bucket, and medialive.CreateInput(Type='MP4_FILE', Sources=[{Url: 's3://<bucket>/clip.mp4'}]).
3. medialive.CreateChannel (SINGLE_PIPELINE) attaching that input, with one output group whose OutputGroupSettings is MediaPackageGroupSettings, Destinations=[{Id:'pkg', MediaPackageSettings:[{ChannelGroup:<group>, ChannelName:<name>}]}] and an output whose OutputSettings.MediaPackageOutputSettings.MediaPackageV2DestinationSettings.OutputUsage=['MULTIVIEW_EQUAL_SIZE_VIEW'] — accepted, settles IDLE.
4. Repeat the same CreateChannel with the only change Destinations=[{Id:'pkg', MediaPackageSettings:[{ChannelId:<name>}]}] (the V1 form), reusing the same InputId.
   AWS: refused 422 UnprocessableEntityException 'outputGroups[0].outputs[0].outputSettings MediaPackage V2 output settings cannot be used with a MediaPackage V1 destination.'
   Emulator: refused ConflictException 'inputId=<id> is already attached'.
