Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: d93fa81ccf5954782f6194cb41a4539f7845f7a8

# resourcegroupstaggingapi: GetResources with TagFilters never returns an SNS topic tagged at CreateTopic, so no tag-based inventory of SNS resources exists

> _Note: this issue was identified against the code base at commit `d93fa81ccf5954782f6194cb41a4539f7845f7a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: GetResources does not report SNS topics in ResourceTagMappingList, so a TagFilters query on a key/value the topic was just created with matches nothing.

AWS: Smithy (resourcegroupstaggingapi, GetResources) takes TagFilters (TagFilterList) and returns ResourceTagMappingList, each entry carrying ResourceARN plus the resource's Tags; the operation is paginated on PaginationToken/ResourceTagMappingList. SNS topics are a tag-supporting resource type (recorded behavior: a topic created with sns:CreateTopic Tags=[{Key,Value}] is returned by GetResources(TagFilters=[{Key: key, Values: [value]}]) with ResourceARN equal to the topic ARN, is NOT returned for a value the topic was never tagged with, and stops being returned after sns:UntagResource removes the key). AWS answers GetResources with HTTP 200 and an empty or populated list; it does not hang.

Emulator: after sns:CreateTopic(Name=<name>, Tags=[{Key: <key>, Value: <value>}]) succeeds, GetResources(TagFilters=[{Key: <key>, Values: [<value>]}]) paginated to exhaustion yields an empty ResourceTagMappingList. The check polls that call every 2 s for its whole 60 s budget and the topic ARN never appears, so the check is killed at the 60 s cap ('Check timed out after 60.0s') before it can even reach the negative-value and post-UntagResource legs. Hypothesis: the tagging API's resource index is not fed by the SNS tag store, so SNS ARNs are invisible to it regardless of the filter.

Why: a client that uses the tagging API as its cross-service inventory — cost allocation, tag-driven automation, compliance sweeps, 'find everything tagged Project=X' — sees zero SNS topics and silently concludes none exist. The failure mode is worse than an error: the call succeeds with an empty page, so callers cannot distinguish 'not supported' from 'nothing tagged'.

Fix: resourcegroupstaggingapi's GetResources handler/state must resolve tagged resources from the shared tag store that sns:CreateTopic/TagResource/UntagResource write to (and apply TagFilters key/value matching and ResourceTypeFilters against those entries), so an SNS topic ARN appears while it carries the key/value and disappears after UntagResource.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

## Evidence
Expected: GetResources(TagFilters=[{Key: key, Values: [value]}]) returns a ResourceTagMappingList containing the just-created topic's ResourceARN; the same call with a value the topic was never tagged with omits it; after sns:UntagResource(TagKeys=[key]) the original query omits it too.
Actual: the filtered GetResources pagination returns an empty ResourceTagMappingList for the whole 60 s poll window, so the first assertion is never satisfied and the check is terminated by the harness cap ('Check timed out after 60.0s'). The tag key/value/topic names in the run are generated per run and are not part of the requirement.

## Steps to Reproduce
1. sns CreateTopic(Name=<unique-name>, Tags=[{Key: <unique-key>, Value: <unique-value>}]) and keep the returned TopicArn.
2. resourcegroupstaggingapi GetResources(TagFilters=[{Key: <unique-key>, Values: [<unique-value>]}]), paginating to exhaustion.
3. Observe ResourceTagMappingList is empty and never contains the TopicArn, however long it is polled.
4. (Unreachable today) repeat with a different value and after sns UntagResource(TagKeys=[<unique-key>]) to confirm the topic is excluded in both cases.
