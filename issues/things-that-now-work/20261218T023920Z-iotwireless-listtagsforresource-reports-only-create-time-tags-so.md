Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-device-profile-tags-list-merge-and-remove
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-device-profile-tags-list-merge-and-remove multicast-group-tag-untag-round-trip
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|ListTagsForResource|2xx->2xx|$.Tags[Key="owner"]
Issue-Key: iotwireless|ListTagsForResource|2xx->2xx|$.Tags[Key="tier"].Value
Issue-Key: iotwireless|ListTagsForResource|2xx->2xx|$.Tags[Key="tier"]
Issue-Key: iotwireless|ListTagsForResource|2xx->2xx|$.Tags[Key="stage"]
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 8e36695d8956bdd5c9b2d7b4c93f1edd6c8b98ab

# iotwireless ListTagsForResource reports only create-time tags, so TagResource and UntagResource mutations are invisible

> _Note: this issue was identified against the code base at commit `8e36695d8956bdd5c9b2d7b4c93f1edd6c8b98ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
4 causes. The iotwireless tag plane is read-only: ListTagsForResource answers 200 with exactly the Tags the resource's CREATE recorded, and no tag written or removed after the create is ever reflected. The read path resolves the ARN and returns the tags held on the resource record (services/service-com-amazonaws-iotwireless-iotwireless/src/state/tags.rs `tags_of`/`tags_for_resource_arn`, called from src/ops/list_tags_for_resource.rs), while nothing in the tag write path updates that record — iotwireless TagResource is still a scaffold stub (open issue 20261217T051729Z-iotwireless-tagresource-stub.md, which carries no replay key for any step below, so these wire divergences are net-new and remain divergent until the read reflects the mutated tag set).

Cause 1 of 4: TagResource merge over a device profile's create-time tags is not reflected.
AWS: Smithy iotwireless#TagResource (POST /tags, httpQuery resourceArn, Tags: TagList length 0..200, success 204) adds the given Tag {Key,Value} pairs to the resource, OVERWRITING the value of a key the resource already carries, and iotwireless#ListTagsForResource (GET /tags, output Tags: TagList) then reports the merged set — the keys from the create plus the keys the tag call added, each with its most recently written value.
Emulator: after a device profile created with one tag key is tagged with a second key and a new value for the existing key, ListTagsForResource still answers the create-time set only: the added entry is missing and the pre-existing key keeps its create-time value (replay: $.Tags[Key="owner"] missing, $.Tags[Key="tier"].Value value_mismatch — the value written by the tag call was not stored).
Why: a client that tags a resource and reads the tags back sees its write silently lost; tag-driven cost allocation, ABAC and inventory tooling concludes the tag was never applied, or re-applies it forever.
Fix: the tag write path for this service's state — the TagResource handler plus the per-resource tag store in src/state/tags.rs — must mutate the resolved record's tag list (upsert by Key) so the existing read in src/ops/list_tags_for_resource.rs reports it.
Traces: iotwireless-device-profile-tags-list-merge-and-remove#task#4.

Cause 2 of 4: UntagResource does not remove a key, and the earlier added key is still absent.
AWS: Smithy iotwireless#UntagResource (DELETE /tags, httpQuery resourceArn + tagKeys, success 204) removes exactly the named keys; a subsequent ListTagsForResource reports the remaining keys — the ones added by TagResource survive, the untagged key is gone.
Emulator: after untagging one key, ListTagsForResource still answers the create-time set: the untagged key is still present ($.Tags[Key="tier"] extra) and the key added earlier by TagResource is still missing ($.Tags[Key="owner"] missing).
Why: a client cannot remove a tag at all — a key it deleted keeps appearing, so any policy or filter keyed on tag absence never takes effect.
Fix: the UntagResource handler and the same per-resource tag store in src/state/tags.rs — removal must delete the named keys from the resolved record's tag list.
Traces: iotwireless-device-profile-tags-list-merge-and-remove#task#6.

Cause 3 of 4: a multicast group tagged only via TagResource lists no tags at all.
AWS: ListTagsForResource on a multicast-group ARN reports every key TagResource wrote to it, even when the group was created with no Tags.
Emulator: the group's create recorded no tags, so the read answers an empty Tags list and both keys written by TagResource are missing ($.Tags[Key="owner"] missing, $.Tags[Key="stage"] missing).
Why: the resource appears untagged to every tag-based consumer, which is indistinguishable from a tagging call that failed — yet the TagResource call itself reported success.
Fix: same tag write path; it must reach the multicast-group record, not only the kinds a create happened to seed.
Traces: multicast-group-tag-untag-round-trip#task#4.

Cause 4 of 4: after untagging one key of a multicast group, the surviving key is still not reported.
AWS: UntagResource removes only the named keys; the other keys TagResource wrote remain and are reported by ListTagsForResource.
Emulator: the read continues to report the create-time (empty) set, so the surviving key is absent ($.Tags[Key="owner"] missing) — the same omission on both the post-untag read and the read that follows it.
Why: a client that removes one tag observes its other tags disappear as well, so tag state cannot be maintained incrementally.
Fix: as above — one stored tag list per resolved resource, written by TagResource/UntagResource and read by ListTagsForResource.
Traces: multicast-group-tag-untag-round-trip#task#7 (same cluster: multicast-group-tag-untag-round-trip#task#9).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service iotwireless, operation ListTagsForResource, all steps HTTP 200 expected and 200 actual, only the body diverges):

1) iotwireless-device-profile-tags-list-merge-and-remove#task#4 — $.Tags[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'jane-doe'}, got None); $.Tags[Key="tier"].Value: value_mismatch (expected 'silver', got 'bronze').
2) iotwireless-device-profile-tags-list-merge-and-remove#task#6 — $.Tags[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'jane-doe'}, got None); $.Tags[Key="tier"]: extra (expected None, got {'Key': 'tier', 'Value': 'bronze'}).
3) multicast-group-tag-untag-round-trip#task#4 — $.Tags[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'field-ops'}, got None); $.Tags[Key="stage"]: missing (expected {'Key': 'stage', 'Value': 'pilot'}, got None).
4) multicast-group-tag-untag-round-trip#task#7 and #task#9 — $.Tags[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'network-ops'}, got None).

The named keys/values above are this corpus's example values; the requirement is that the reported key set equals the create-time set plus every TagResource write (last value wins) minus every UntagResource key.

Code: src/ops/list_tags_for_resource.rs calls crate::state::tags_for_resource_arn, which returns `tags_of(resource)` — the tags "its create recorded" (src/state/tags.rs lines 238-291). No tag-write path updates that list; TagResource is still a scaffold stub (services/.../src/ops/tag_resource.rs).

## Steps to Reproduce
1. Boot the emulator and create an iotwireless resource with Tags, e.g. CreateDeviceProfile with Tags=[{Key:tier,Value:bronze}] (and separately a multicast group with no Tags).
2. Call TagResource with that resource's ARN and Tags=[{Key:owner,Value:jane-doe},{Key:tier,Value:silver}].
3. Call ListTagsForResource with the same resourceArn: AWS reports owner=jane-doe and tier=silver; the emulator reports only tier=bronze.
4. Call UntagResource with tagKeys=[tier], then ListTagsForResource again: AWS reports owner only; the emulator still reports tier=bronze and never owner.
5. Replay iotwireless-device-profile-tags-list-merge-and-remove (task#4, task#6) and multicast-group-tag-untag-round-trip (task#4, task#7, task#9).
