Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-telemetry-pipeline-workflow
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-telemetry-pipeline-workflow
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.aws:tag:domain
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: a4a4f0dec165d5a06708afb97f7ba798710166b9

# ListTagsForResource drops tag keys in the reserved aws: namespace instead of returning them

> _Note: this issue was identified against the code base at commit `a4a4f0dec165d5a06708afb97f7ba798710166b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: ListTagsForResource omits a tag whose key lives in the colon-qualified `aws:` namespace (here `aws:tag:domain`), even though the tag was accepted on the resource earlier in the same fixture and every other tag on that resource is returned.

AWS: Smithy (com.amazonaws.observabilityadmin) models ListTagsForResource with a required output member `Tags` targeting `TagMapOutput` (map<String,String>) and a 200 response; the tag-write surface (TagResource.Tags -> TagMapInput, key TagKey @length 1..128 @pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, value TagValue @length 0..256 same pattern) explicitly admits `:` in a key, so `aws:tag:domain` is a well-formed, storable tag key for this service. Nothing in the model excludes colon- or `aws:`-prefixed keys from the read path: whatever key a write accepted, the read returns. The recording confirms this — the recorded 200 response for ListTagsForResource carries `Tags` including the `aws:tag:domain` entry alongside the resource's other tags.

Emulator: answers 200 with a `Tags` map that is missing that entry entirely — replay reports `$.Tags.aws:tag:domain: missing (expected 'prod', got None)`. The status, the envelope and the remaining tag entries all match, so only the reserved-namespace key is lost. Hypothesis: the tag store or the ListTagsForResource projection filters out keys beginning with `aws:` (treating them as AWS-managed/system tags), or the key is discarded at write time on that same prefix test, so it can never be read back.

Why: a client that tags a telemetry pipeline with a colon-qualified key and then reads its tags back sees the tag vanish. Any caller that round-trips tags — infrastructure tooling that reads current tags before computing a TagResource/UntagResource delta, cost/ownership attribution keyed on a domain tag, or a CloudFormation-style drift comparison — concludes the tag was never applied and either re-applies it forever or reports spurious drift. Because the operation still answers 200 with a well-formed map, the loss is silent: there is no error for the client to react to.

Fix: the ListTagsForResource handler's output projection for this service, and the tag state it reads from — remove the reserved-prefix/`aws:` key filtering so that every key a TagResource write accepted (i.e. every key matching TagKey's pattern, colons included) is returned verbatim by the read path. If the drop happens on write, the same filter in TagResource's state update must go too; the model gives no basis for rejecting or hiding such a key on either side.

Traces: observabilityadmin-telemetry-pipeline-workflow#task#7 (representative) and the same divergence again at observabilityadmin-telemetry-pipeline-workflow#task#10, i.e. the tag is still absent on a later re-read in the same pipeline workflow. Not covered by any open issue: the three open observabilityadmin-related issues concern unauthorized telemetry-pipeline writes (20261105T122721Z..., 20261217T091144Z...) and a missing CloudFormation resource type (20261209T124555Z...), none of which touch the tag read path; replay reported no `owned_by` for this cluster.

## Evidence
Replay cluster `service=observabilityadmin|ListTagsForResource|status=200->200|keys=$.Tags.aws:tag:domain`.
Expected (recorded AWS response): HTTP 200, body `Tags` map containing the entry `"aws:tag:domain": "prod"` together with the resource's other tags.
Actual (emulator): HTTP 200, `Tags` map present and otherwise matching, but with no `aws:tag:domain` member at all — replay detail: `$.Tags.aws:tag:domain: missing (expected 'prod', got None)`.
The tag key `aws:tag:domain` is the fixed shape of the defect (a colon-qualified key in the `aws:` namespace); `prod` is this recording's value and is not itself a requirement. No status or error-code divergence: both sides answer 200, so the only difference is the lost map entry.
Affected steps: observabilityadmin-telemetry-pipeline-workflow#task#7, observabilityadmin-telemetry-pipeline-workflow#task#10 (affected_count 2).
Smithy references used: ListTagsForResource output `Tags` -> TagMapOutput (map<String,String>, required); TagResource input `Tags` -> TagMapInput (@length 1..50) with key TagKey @length 1..128 @pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` — the pattern admits `:`, so the key is valid input for this service.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `observabilityadmin-telemetry-pipeline-workflow` from trace set simparity-wire-aws-v1.
2. The fixture creates a telemetry pipeline and tags it, including a colon-qualified key in the reserved namespace (`aws:tag:domain`).
3. At step `task#7`, call ListTagsForResource (POST /ListTagsForResource) with the pipeline's ResourceARN.
4. Observe HTTP 200 whose `Tags` map contains the resource's other tags but omits the `aws:tag:domain` entry; the recorded AWS response includes it.
5. Step `task#10` re-reads the tags later in the same workflow and the entry is still absent, confirming the key is lost rather than eventually consistent.
