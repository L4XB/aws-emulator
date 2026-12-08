Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Commit: 5d7409718ce74359ec3ef2501072652250de783b

# resourcegroupstaggingapi__sns: GetResources with a TagFilters key/value never returns an SNS topic tagged at CreateTopic time, so the tag-inventory scenario reaches no verdict inside the 60 s ceiling

> _Note: this issue was identified against the code base at commit `5d7409718ce74359ec3ef2501072652250de783b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: an SNS topic created with inline `Tags` is absent from the Resource Groups Tagging API inventory, so `GetResources` with a matching `TagFilters` entry returns it never — not late, never — and a client that polls for it burns its whole budget.

AWS: `GetResources` is the cross-service tag inventory. Smithy (resourcegroupstaggingapi 2017-01-26): `GetResources` input `TagFilters` -> `TagFilterList` (@length 0..50), output `ResourceTagMappingList` with `ResourceARN` + `Tags`, paginated by `PaginationToken`/`ResourcesPerPage`; the modeled errors are only `InternalServiceException`, `InvalidParameterException`, `PaginationTokenExpiredException`, `ThrottledException` — a filter that matches nothing is not an error, it is a 200 with an empty `ResourceTagMappingList`. The model documents the filter semantics on `GetResourcesInput$TagFilters`: "Specifies a list of TagFilters (keys and values) to restrict the output to only those resources that have tags with the specified keys and, if included, the specified values"; a filter carrying one value for a key matches resources tagged with exactly `key=value` (`GetResources({filter1})` where `filter1={key1,{value1}}` "returns resources tagged with key1=value1"), and a filter naming a value the resource does not carry matches it not at all. An SNS topic is a taggable resource and `CreateTopic`'s `Tags` member is the documented way to tag it at creation (https://docs.aws.amazon.com/sns/latest/dg/sns-tags.html), so the topic ARN must become visible to `GetResources` under that key/value, and must stop being visible under that key once `UntagResource` removes the key. The inventory is eventually consistent, which is why the check polls rather than asserting on the first call.

Emulator: the check creates a topic with `sns.create_topic(Name=..., Tags=[{Key: k, Value: v}])`, then polls `GetResources(TagFilters=[{"Key": k, "Values": [v]}])` through the paginator every 2 s with a 60 s budget. The topic ARN never appears: the polling loop never satisfies `arns` and the check is cut at the harness's 60.0 s ceiling ("Check timed out after 60.0s") with the first assertion still unevaluated. Every call in that loop evidently answered 200 with an empty `ResourceTagMappingList` — nothing is refused, the resource is simply not in the inventory — so the two later legs of the scenario (the negative filter on a value the topic was never tagged with, and the disappearance of the match after `sns.untag_resource(ResourceArn=..., TagKeys=[k])`) are unreachable and untested. The sibling `resourcegroupstaggingapi__sns` check and the rgta checks for lambda, ec2, ecs, elbv2, events, glue, kms, logs, s3, dynamodb, scheduler, secretsmanager, sqs, ssm and stepfunctions all pass, which localizes this to the SNS leg of the inventory rather than to `GetResources`' filter evaluation in general.

Why: a client relying on AWS's behavior uses `GetResources` as the authoritative, account-wide answer to "which resources carry this tag" — cost-allocation and tag-compliance reporting, tag-based cleanup of orphaned resources, and `TagResources`/`UntagResources` fan-out driven off that list. Against this emulator SNS topics are invisible to all of it: a tag-driven inventory silently under-reports (a topic that IS tagged is reported as untagged, so it is never cleaned up, never cost-attributed, and a compliance sweep passes an account it should flag), and because the miss is an empty success rather than an error, no caller can distinguish "no such resource" from "not indexed" and retry logic that polls for eventual consistency hangs until its own deadline.

Fix: the tag-inventory registration on the SNS side — `CreateTopic`'s handling of the inline `Tags` member must publish the topic ARN and its tags into the same inventory `GetResources` reads (and `UntagResource` must retract the key from it), or, if SNS resources are meant to be projected into the inventory at query time, the resourcegroupstaggingapi `GetResources` handler's resource-type enumeration is missing its SNS topic source. Either way the state shared between the SNS topic store and the tagging inventory is the component at fault, not the `TagFilters` matcher.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

## Evidence
Check: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one — verdict: mismatch, "Check timed out after 60.0s".

Expected (AWS): after `CreateTopic(Name=<name>, Tags=[{Key: <key>, Value: <value>}])` returns `TopicArn`, `GetResources(TagFilters=[{Key: <key>, Values: [<value>]}])` eventually returns a 200 whose `ResourceTagMappingList` contains an entry with `ResourceARN == <TopicArn>` and `Tags` including `<key>=<value>`; `GetResources(TagFilters=[{Key: <key>, Values: [<other-value>]}])` returns 200 with that ARN absent; and after `UntagResource(ResourceArn=<TopicArn>, TagKeys=[<key>])` the first filter stops returning the ARN. (The names/values above are per-run placeholders from `ctx.unique_name`, not literal requirements.)

Actual (emulator): the paginated `GetResources(TagFilters=[{Key: <key>, Values: [<value>]}])` poll returns 200 with an empty `ResourceTagMappingList` on every iteration for the full 60 s budget, so `arns` stays empty, the loop never settles, and the harness cuts the check at its 60.0 s ceiling before the first assertion (`assert topic_arn in matching`) is ever evaluated. No error code and no non-2xx is involved — the divergence is a successful response that omits a tagged resource. The negative-filter leg and the post-`UntagResource` leg never run.

## Steps to Reproduce
1. Boot the emulator and point an SNS client and a resourcegroupstaggingapi client at it.
2. key = <unique>, value = <unique>, name = <unique>.
3. sns.create_topic(Name=name, Tags=[{"Key": key, "Value": value}]) -> note TopicArn.
4. Poll rgta.get_paginator("get_resources").paginate(TagFilters=[{"Key": key, "Values": [value]}]) every 2 s and union ResourceARN over all pages.
5. Observe the union stays empty indefinitely (60 s budget exhausted); on AWS TopicArn appears. Each response is HTTP 200 with "ResourceTagMappingList": [].
6. (Unreachable today) repeat the poll with Values=[<a value never applied>] and confirm TopicArn is absent; then sns.untag_resource(ResourceArn=TopicArn, TagKeys=[key]) and confirm TopicArn stops matching the original filter.
