Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-empty-input-template-restores-the-raw-source-record pipes.update-pipe-empty-enrichment-input-template-passes-the-raw-record-to-the-enrichment pipes.update-pipe-empty-filters-array-removes-the-filter-and-dropped-shapes-flow pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it pipes.s3-log-destination-receives-pipe-execution-records-as-json
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-empty-input-template-restores-the-raw-source-record|run#16|AssertionError|assert "InputTemplate" not in target_params, (
Issue-Key: pipes.update-pipe-empty-enrichment-input-template-passes-the-raw-record-to-the-enrichment|run#25|AssertionError|assert "InputTemplate" not in after.get("EnrichmentParameters", {}), (
Issue-Key: pipes.update-pipe-empty-filters-array-removes-the-filter-and-dropped-shapes-flow|run#23|AssertionError|assert "FilterCriteria" not in updated["SourceParameters"], (
Issue-Key: pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept|run#18|AssertionError|assert sqs_after == {"BatchSize": 4}, (
Issue-Key: pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it|run#30|AssertionError|assert "MaximumRetryAttempts" not in reset, (
Issue-Key: pipes.s3-log-destination-receives-pipe-execution-records-as-json|run#26|AssertionError|assert dest.get("OutputFormat") == "json", f"an S3 destination sent without OutputFormat reads back {dest!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 43c32ac38ea1c0ffd39e2c4c65cd556907c216e2

# pipes: UpdatePipe stores empty values instead of clearing them and merges parameter objects instead of replacing them whole, and DescribePipe omits the defaulted S3 log OutputFormat

> _Note: this issue was identified against the code base at commit `43c32ac38ea1c0ffd39e2c4c65cd556907c216e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
Four distinct root causes in how the pipes emulator applies an UpdatePipe to stored state and how DescribePipe reads it back. Each is numbered with its own failing check ids; all four must be closed before this issue is submitted.

Cause 1 of 4: an empty InputTemplate does not remove the template.
AWS: recorded behavior only. UpdatePipe with TargetParameters.InputTemplate = "" (and likewise EnrichmentParameters.InputTemplate = "") REMOVES the template: DescribePipe afterwards reports those parameters with NO InputTemplate member at all, and the pipe resumes passing the raw source record to the target/enrichment.
Emulator: persists the empty string. DescribePipe reports TargetParameters {'InputTemplate': ''} and EnrichmentParameters {'InputTemplate': ''}, so the member is present and empty rather than absent.
Why: a client that clears a template by sending "" reads back a pipe that still declares a template, and any round-trip of DescribePipe output back into UpdatePipe re-sends an empty template; the raw-record behavior the clear was meant to restore cannot be confirmed from the API.
Fix: UpdatePipe's parameter-application state logic — an empty InputTemplate is a removal, not a stored value — for both target and enrichment parameters.
Traces: pipes.update-pipe-empty-input-template-restores-the-raw-source-record, pipes.update-pipe-empty-enrichment-input-template-passes-the-raw-record-to-the-enrichment.

Cause 2 of 4: an empty Filters array does not remove the filter.
AWS: recorded behavior only. UpdatePipe with SourceParameters.FilterCriteria = {"Filters": []} leaves the pipe with NO filter: DescribePipe's SourceParameters afterwards contains no FilterCriteria member, and records that the old pattern dropped start flowing again.
Emulator: DescribePipe reports SourceParameters {'FilterCriteria': {'Filters': []}, 'SqsQueueParameters': {'BatchSize': 1}} — the empty criteria object is stored and read back.
Why: a client that removes filtering by sending an empty Filters array cannot tell from DescribePipe that the filter is gone, and tooling that diffs desired against actual state sees a permanent drift.
Fix: UpdatePipe's source-parameter application — an empty Filters list clears FilterCriteria from the stored pipe.
Traces: pipes.update-pipe-empty-filters-array-removes-the-filter-and-dropped-shapes-flow.

Cause 3 of 4: a parameters object sent to UpdatePipe is merged field-by-field instead of replacing the stored object whole.
AWS: recorded behavior only. The parameter STRUCTURES of UpdatePipe are replaced wholesale: an update naming SqsQueueParameters {BatchSize: 4} leaves SqsQueueParameters exactly {BatchSize: 4} — a MaximumBatchingWindowInSeconds set by an earlier call is gone; an update naming KinesisStreamParameters without MaximumRetryAttempts drops the previously set bound back to its default (unset), so MaximumRetryAttempts is absent from DescribePipe.
Emulator: merges the incoming object into the stored one, so omitted siblings survive — SqsQueueParameters read back as {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 25}, and KinesisStreamParameters read back as {'BatchSize': 7, 'MaximumRetryAttempts': 3, 'StartingPosition': 'LATEST'} after an update that omitted MaximumRetryAttempts.
Why: a client cannot clear any parameter member by omitting it — the documented way to revert a setting to its default — so stale batching windows and retry bounds keep governing delivery after an update meant to remove them.
Fix: UpdatePipe's state merge for SourceParameters/TargetParameters/EnrichmentParameters — the named parameters structure replaces the stored one in full.
Traces: pipes.update-pipe-sqs-source-parameters-object-is-replaced-whole-and-siblings-kept, pipes.kinesis-source-maximum-retry-attempts-is-unset-until-given-and-an-update-without-it-drops-it.

Cause 4 of 4: an S3 log destination created without OutputFormat reads back with no OutputFormat.
AWS: Smithy S3LogDestination.OutputFormat targets S3OutputFormat and is documented `EventBridge currently only supports json formatting`; a CreatePipe that omits OutputFormat is stored with the default and DescribePipe reports LogConfiguration.S3LogDestination.OutputFormat = "json" alongside BucketName/Prefix/BucketOwner.
Emulator: DescribePipe reports the destination as {'BucketName': ..., 'Prefix': 'pipe-logs', 'BucketOwner': '<account>'} with the OutputFormat member absent.
Why: a client reading back its log configuration cannot tell what format the records are written in, and a describe-then-update round trip drops the format.
Fix: the CreatePipe/UpdatePipe LogConfiguration state (default materialization) or the DescribePipe serializer for S3LogDestination.
Traces: pipes.s3-log-destination-receives-pipe-execution-records-as-json.

## Evidence
Cause 1 — "after an empty InputTemplate update DescribePipe still reports TargetParameters {'InputTemplate': ''}" and "an empty InputTemplate should remove the template; DescribePipe shows {'InputTemplate': ''}"; AWS reports those parameter objects with no InputTemplate member.
Cause 2 — "an empty Filters array should leave the pipe with no filter, DescribePipe shows {'FilterCriteria': {'Filters': []}, 'SqsQueueParameters': {'BatchSize': 1}}"; AWS reports SourceParameters with no FilterCriteria member.
Cause 3 — "after an update naming only BatchSize 4, SqsQueueParameters read back as {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 25}; the batching window of 25 should not survive" (expected exactly {'BatchSize': 4}), and "an update omitting MaximumRetryAttempts should drop the bound of 3 back to the default; got {'BatchSize': 7, 'MaximumRetryAttempts': 3, 'StartingPosition': 'LATEST'}".
Cause 4 — "an S3 destination sent without OutputFormat reads back {'BucketName': 'sim2real-pipes-s3json-...', 'Prefix': 'pipe-logs', 'BucketOwner': '000000000000'}"; expected OutputFormat == 'json'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: create a pipe with TargetParameters.InputTemplate set, UpdatePipe with InputTemplate "", then DescribePipe; repeat with EnrichmentParameters.InputTemplate.
3. Cause 2: create a pipe with SourceParameters.FilterCriteria.Filters holding one pattern, UpdatePipe with FilterCriteria {"Filters": []}, then DescribePipe.
4. Cause 3: create a pipe with SqsQueueParameters {BatchSize: 1, MaximumBatchingWindowInSeconds: 25}, UpdatePipe with SqsQueueParameters {BatchSize: 4}, then DescribePipe; and with a Kinesis source, set MaximumRetryAttempts 3 then UpdatePipe with KinesisStreamParameters omitting it, then DescribePipe.
5. Cause 4: CreatePipe with LogConfiguration.S3LogDestination {BucketName, Prefix} and no OutputFormat, then DescribePipe.
6. Replay the checks in trace_ids.
