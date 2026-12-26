Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: cdba6db6ff02efde3fdbe1345343f6d8cbdfd154

# resourcegroupstaggingapi__sns: GetResources never reports an SNS topic tagged at CreateTopic, so a TagFilters query for its exact tag value never converges

> _Note: this issue was identified against the code base at commit `cdba6db6ff02efde3fdbe1345343f6d8cbdfd154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: a tag-inventory read of the Resource Groups Tagging API does not discover an SNS topic that was tagged by the owning service (`CreateTopic` with `Tags`), so a `GetResources` poll for that exact tag key/value never produces the topic and the client spins until its own budget runs out.

AWS: `GetResources` "Returns all the tagged or previously tagged resources that are located in the specified Amazon Web Services Region for the account" and answers `ResourceTagMappingList` of `{ResourceARN, Tags}` (Smithy: resourcegroupstaggingapi#GetResources, output members `ResourceTagMappingList` / `PaginationToken`; input `TagFilters` TagFilterList — "restrict the output to only those resources that have tags with the specified keys and, if included, the specified values", keys AND-ed, each key's `Values` OR-ed). An SNS topic is a taggable resource whose tags may be supplied on `CreateTopic` (Smithy: sns#CreateTopic member `Tags`), so after `CreateTopic(Name=..., Tags=[{Key=k,Value=v}])` a `GetResources(TagFilters=[{Key: k, Values: [v]}])` against the same Region must include that topic's ARN in `ResourceTagMappingList` — within seconds, and certainly with a 200 answer to each call. A query for a value the topic was never tagged with must not include it, and after `UntagResource` removes the key the topic must stop matching the key/value filter.

Emulator: the check polls `GetResources` through the botocore paginator every 2s for up to 60s, waiting for the just-created, just-tagged topic ARN to appear under `TagFilters=[{Key: k, Values: [v]}]`. It never appears (or a call never returns at all): the check is killed by the harness at exactly its 60s limit — `Error: Check timed out after 60.0s` — having never obtained a non-empty `ResourceTagMappingList` for a key/value that one topic in the serving Region carries. No error code or non-2xx was observed; the divergence is a report that stays empty (or an answer that does not come back) where AWS reports one row.

Why: a client relying on AWS's behavior uses `GetResources` as the account's tag inventory — cost-allocation reporting, Tag Editor-style searches, and any "find everything tagged owner=team-x" automation. Against this emulator such a client sees an empty inventory for SNS topics forever, or hangs on the call: it concludes the resource is untagged (or does not exist), skips it in reconciliation, and a poll-until-present loop like this check's burns its whole budget and then fails. The two negative halves of the behavior (a non-matching value, and a key removed by `UntagResource`) are never even reached, so the whole tag-discovery path for the `sns` namespace is unusable.

Fix: the GetResources handler's projection over the owning services and the tag-filter selection it feeds — `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/src/ops/get_resources.rs` together with the shared projection in that crate's `src/state.rs` (`reported_resources` / `resources_in_region`) and the SNS owner arm of `src/state/owners.rs` (`tagged_resources`). Make an SNS topic that carries tags in the SNS store a row of the Region-scoped projection, returned with its tag set and selected by a `TagFilters` entry naming its key and value, and make every `GetResources` call answer promptly (the projection takes each owner's lock in turn, so verify no owner-lock ordering can leave the call unanswered). The negative cases the same check asserts must hold once the positive one does: a filter value the topic never carried must not select it, and after `UntagResource` the topic must no longer match the key/value filter.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one (the only unowned failure in this service group; the other open `*-resourcegroupstaggingapi-*` issues all concern EC2 `TagResources`/`UntagResources` per-resource failure codes and do not cover this read path).

## Evidence
Check: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one (group tag-inventory, axis:happy-path, concern:representation, plane:control).

Expected (AWS): after `sns.create_topic(Name=<unique>, Tags=[{"Key": <unique-key>, "Value": <unique-value>}])`, a paginated `rgta.get_resources(TagFilters=[{"Key": <unique-key>, "Values": [<unique-value>]}])` returns 200 with `ResourceTagMappingList` containing one entry whose `ResourceARN` is the created topic's ARN (shape `arn:aws:sns:<region>:<account>:<topic-name>`) and whose `Tags` include that key/value. Then the same call with a value the topic was never tagged with returns a list NOT containing that ARN, and after `sns.untag_resource(ResourceArn=<topic-arn>, TagKeys=[<unique-key>])` the original key/value filter no longer returns it.

Actual (emulator): `Error: Check timed out after 60.0s`. The check's helper `_get_resources` paginates `get_resources` with that `TagFilters` entry every 2s for a 60s budget and never collects the topic ARN; the harness kills the check at its 60s cap. No `ClientError`, no error code, no non-2xx — the answer is an empty (or never-delivered) `ResourceTagMappingList` for a tag key/value that exactly one topic in the serving Region holds. Because the first assertion is never satisfied, the two negative assertions (a different value must not match; an untagged key must stop matching) were never exercised.

Values note: the key, value and topic name are per-run unique names (`sim2real-xsvc-rgta-key-*`, `sim2real-xsvc-rgta-value-*`, `sim2real-xsvc-rgta-topic-*`) and the ARN's region/account are environment-specific — the requirement is that the tagged topic is reported for its own key/value, not these literal strings.

## Steps to Reproduce
1. Boot the emulator and point a botocore session at it with credentials whose scope names the serving Region.
2. `sns.create_topic(Name="rgta-topic-1", Tags=[{"Key": "rgta-key-1", "Value": "rgta-value-1"}])` -> note the returned `TopicArn`.
3. `rgta = client("resourcegroupstaggingapi")`; iterate `rgta.get_paginator("get_resources").paginate(TagFilters=[{"Key": "rgta-key-1", "Values": ["rgta-value-1"]}])` and collect every `ResourceTagMappingList[].ResourceARN`.
   Expected: the set contains the topic ARN from step 2, with `Tags` carrying rgta-key-1=rgta-value-1. Observed: the set is empty (or the call does not return), on every retry for 60s.
4. Repeat step 3 with `Values=["rgta-value-other"]` — the topic ARN must be absent (never reached today).
5. `sns.untag_resource(ResourceArn=<TopicArn>, TagKeys=["rgta-key-1"])`, then repeat step 3 — the topic ARN must be absent (never reached today).
