Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# resourcegroupstaggingapi__sns: a GetResources TagFilters query for an SNS topic's create-time tag never settles — the check exhausts its whole 60 s budget

## Resolution (cause declined: the emulator already answers every leg; the replay key is unreachable from the client side)

The one cause is DECLINED, not implemented. Measured on the emulator a client actually dials —
`build_router` with every service on one engine, and the STARTED binary over TLS with a real SigV4
signature — `sns:CreateTopic(Name, Tags=[{K, V}])` followed immediately by
`GetResources(TagFilters=[{Key: K, Values: [V]}])` answers 200 with the minted `TopicArn` and
exactly that tag set on the FIRST read, with no token left to follow; a value the topic never
carried selects nothing, and `sns:UntagResource` withdraws it from every form of that filter.
Nothing is slow and nothing is missing.

What the 60 s ceiling cuts is the scenario's own waiting: its helper polls for a NON-EMPTY page,
and two of its three legs have the EMPTY page as their correct answer — a value of the key the
topic never carried, and the key/value query after the untag ("If you specify a filter … the
response returns only those resources that are currently tagged", `GetResourcesInput$TagFilters`)
— so each burns its own poll budget before returning it, and those budgets sum past the ceiling.
Making either answer non-empty would both contradict the model and fail the scenario's own "must
not be returned" assertions, as the earlier record
`20261215T170354Z-resourcegroupstaggingapi-sns-resourcegroupstaggingapi-getresources-never-returns-an-sns-topic-tagged.md`
measured by instrumenting the handler.

What the resolution adds is the one proof that was still missing: the owning crate's suites mount
this API beside Amazon SNS on an engine of their own, so none of them could show that the
ASSEMBLED emulator answers the same way. `core/router/tests/all/rgta_assembled_index_reports_an_sns_topics_own_tags.rs`
walks one topic through the whole sequence on the production router — discovered by every filter
form that names the pair it holds, excluded by every form that does not (each asserted to be the
modelled success with an empty list and a walk that ends), withdrawn from all of them once
`UntagResource` removes the key, with that service's own `ListTagsForResource` as the round trip —
over a table spanning how the pair reached the topic, four Regions and the spellings a tag key and
value admit.

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
One net-new cause in the Resource Groups Tagging API's projection over Amazon SNS topics.

Cause 1 of 1: a GetResources query filtered by the key/value an SNS topic was tagged with at CreateTopic time does not settle — the polling loop that waits for the topic to be listed runs its whole budget and the check is killed at 60.0 s without ever reaching an assertion.

AWS: Smithy (resourcegroupstaggingapi): GetResources takes TagFilters (TagFilterList, @length 0..50; each TagFilter carries a Key with optional Values) and answers ResourceTagMappingList of ResourceTagMapping{ResourceARN, Tags, ComplianceDetails}; it is @paginated (inputToken/outputToken PaginationToken, items ResourceTagMappingList, pageSize ResourcesPerPage) and models InvalidParameterException (client, 400), PaginationTokenExpiredException (400), ThrottledException (400), InternalServiceException (500). The operation's own documentation states it "Returns all the tagged or previously tagged resources that are located in the specified Amazon Web Services Region for the account" and that TagFilters "restrict the output to only those resources that have tags with the specified keys and, if included, the specified values". A tag written by the OWNING service — here sns:CreateTopic's Tags member, and sns:TagResource/UntagResource — is part of the resource's tag set, so a topic carrying key=<K> value=<V> is returned by GetResources(TagFilters=[{Key:<K>,Values:[<V>]}]) (allowing for the service's eventual consistency), is NOT returned for a value the topic was never tagged with, and stops matching that key/value filter once sns:UntagResource removes the key. The key, value and topic name are per-request values; the requirement is the match semantics, not any one of them.

Emulator: the check resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one creates a topic with a unique Tags=[{Key:<K>,Value:<V>}] pair and then polls GetResources(TagFilters=[{Key:<K>,Values:[<V>]}]) through the botocore paginator every 2 s. Replay verdict: "Error: Check timed out after 60.0s" — no assertion was ever reached, so the first wait (the one that waits for the tagged topic to appear, budget 60 s) is the loop that consumed the budget: the emulator never returned the topic for its own create-time tag inside that window, or a GetResources call in that loop never completed.

Hypothesis (neither the model nor the recording states this; it is the code path the symptom points at): the SNS half of the tagging projection — crate::state::owners::tagged_resources' owner_sns arm (services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/src/state/owners.rs, the `topics_in_region(region)` walk) — does not surface the topic for the serving Region, or GetResources' pagination over that projection does not terminate for a TagFilters query, so the paginator never yields a page that names the topic. Note that this check's own polling budgets (a 10 s negative wait plus a 60 s post-untag wait) sum to more than the 60 s check cap, so once the first wait is slow at all the check can only end in this timeout; the emulator-side fact the replay establishes is that the tag-filter query did not surface the topic promptly.

Why: GetResources is the account-wide tag inventory. A client that tags an SNS topic at create time and then discovers it by tag — cost allocation, tag-based audits, Tag Editor-style tooling, tag-driven automation — sees the topic as untagged/absent indefinitely, i.e. the inventory silently omits a resource that carries the tag it is being queried for.

Fix: the resourcegroupstaggingapi GetResources handler and the SNS arm of its owner projection (the tagged_resources walk over SNS topics and, if the query itself does not terminate, the GetResources paging of a TagFilters-filtered selection). Related but NOT covering this: open issue 20261216T213337Z-resourcegroupstaggingapi-a-de-tagged-resource-is-dropped-from.md describes the tagging index dropping de-tagged resources and tag writes not reaching apigatewayv2/MediaConvert native tags; it names no SNS cause and does not carry this check's replay key.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one

## Evidence
Expected (AWS): after sns:CreateTopic(Name=<name>, Tags=[{Key:<K>, Value:<V>}]) returns TopicArn, rgt:GetResources(TagFilters=[{Key:<K>, Values:[<V>]}]) — paginated to exhaustion — lists that TopicArn in ResourceTagMappingList; the same query with Values:[<other value>] does not list it; after sns:UntagResource(ResourceArn=TopicArn, TagKeys=[<K>]) the original key/value query no longer lists it.

Actual (emulator): the first poll never yields the topic. The whole check is killed before any assertion runs:
  Error: Check timed out after 60.0s
The poll it dies in is _get_resources(rgta, key, value, budget_s=60.0, poll_s=2.0), which returns as soon as GetResources names ANY ARN for TagFilters=[{Key: key, Values: [value]}] — so it only runs to its deadline when the emulator keeps answering with an empty ResourceTagMappingList (or does not answer) for the topic's own create-time tag. No HTTP status or error code diverged: GetResources did not refuse the call, it answered without the resource.

Sibling evidence that the per-resource and cross-service plumbing is otherwise live: the other check under this heading passes (resourcegroupstaggingapi__sns 1/2), and resourcegroupstaggingapi__sqs is 4/4 — so the defect is specific to the SNS-topic tag projection/query path, not to tagging as a whole.

## Steps to Reproduce
1. sns:CreateTopic(Name=<unique name>, Tags=[{Key: <unique key>, Value: <unique value>}]) and keep the returned TopicArn.
2. Poll rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<unique value>]}]) through the paginator every 2 s for up to 60 s and collect every ResourceARN.
   AWS: the TopicArn appears (first or within a few seconds). Emulator: the collected set stays empty for the whole budget and the check is killed at 60.0 s.
3. (Blocked by step 2, part of the same check) rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<a value the topic was never tagged with>]}]) must not list the TopicArn.
4. (Blocked by step 2) sns:UntagResource(ResourceArn=TopicArn, TagKeys=[<unique key>]), then rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<unique value>]}]) must no longer list the TopicArn.
Replay: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
