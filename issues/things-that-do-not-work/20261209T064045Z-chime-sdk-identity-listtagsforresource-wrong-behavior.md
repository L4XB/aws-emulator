Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: ecbeca7dd842c6a55bc809606e39d3da9d04c1a4

# ListTagsForResource emits Tags as an empty array, which TagList's modelled @length(min: 1) forbids

_Filed: 2026-12-09T06:40:45Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ecbeca7dd842c6a55bc809606e39d3da9d04c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListTagsForResourceResponse$Tags` targets `TagList`, and the model constrains that list to `@length(min: 1, max: 50)`. The handler nevertheless always sets the member, even when the shared tag directory holds no pairs for the ARN — so a resource with no tags (one created without `Tags`, or one whose last key `UntagResource` just removed) is answered `200 {"Tags": []}`, an empty list the modelled minimum forbids. The member is `Option<Vec<Tag>>` on the generated output type, so the handler already has the representation for "no tags" that the model admits (the member left out); it deliberately chooses the one it does not. The crate itself states the very same rule about the very same shape where it reads the member on the way IN ("`TagList` is `@length(min: 1)`, so the member is either absent or non-empty") and then breaks it on the way out.

## Evidence

The model constrains the response member (smithy_query query="shape" shape="ListTagsForResourceResponse,TagList"):

```
"ListTagsForResourceResponse": {"type": "structure", "members": {
    "Tags": {"target": "TagList", "length": {"min": 1, "max": 50}, "type": "list", "doc": "<p>The tag key-value pairs.</p>"}}}
"TagList": {"type": "list", "length": {"min": 1, "max": 50}, "member": "Tag"}
```

The handler emits an empty list anyway — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_tags_for_resource.rs:188-198:

```
        let tags: Vec<Tag> = shared
            .tags_of(&input.resource_arn)
            .into_iter()
            .map(|(key, value)| Tag { key, value })
            .collect();

        Ok(ListTagsForResourceOutput {
            // The member is reported even when the resource carries no tags: the answer
            // is the list of its tags, which is then empty, not an absent member.
            tags: Some(tags),
        })
```

`tags_of` answers an empty vector for an ARN the directory holds no entry for — services/common/src/chime_tags.rs:227-238:

```
    /// The tags of `resource_arn`, in key order; empty for a resource the directory holds
    /// no entry for.
    pub fn tags_of(&self, resource_arn: &str) -> Vec<(String, String)> {
```

and `untag` DROPS the directory entry once the last key goes, so "no tags" is reachable through this service's own routes — services/common/src/chime_tags.rs:221-223:

```
        if tags.is_empty() {
            self.forget(resource_arn);
        }
```

The absent-member representation exists on the generated type — src/ops/types/list_tags_for_resource_types.rs:22-23:

```
pub struct ListTagsForResourceOutput {
    pub tags: Option<Vec<Tag>>,
```

And the crate states the same `@length(min: 1)` rule for the same shape in its own comments — src/ops/create_app_instance.rs:175:

```
        // `TagList` is `@length(min: 1)`, so the member is either absent or non-empty, and
```

Test coverage: the tagging tests read the member defensively, so omitting it when empty keeps every assertion green. tests/all/resource_tagging.rs:83-101:

```
async fn list(emulator: &Emulator, arn: &str) -> (u16, BTreeMap<String, String>) {
    ...
    let tags = body["Tags"]
        .as_array()
        .map(|entries| { ... })
        .unwrap_or_default();
    (status, tags)
}
```

and the row that exercises the empty case asserts only on the collapsed map — tests/all/resource_tagging.rs:931-945:

```
            // The untag names the one key that write applied, so the resource is left
            // carrying none and the listing reports that empty set rather than a refusal.
            ...
            assert_eq!(
                (status, &listed),
                (200, &BTreeMap::new()),
```

## Steps to Reproduce

1. Create an app instance with no `Tags`: `POST /app-instances` with `{"Name":"ai","ClientRequestToken":"tok-1"}` and note the minted `AppInstanceArn`.
2. Read its tags: `GET /tags?arn=<AppInstanceArn>`.
3. Observe the body is `{"Tags": []}` — an empty list, while `ListTagsForResourceResponse$Tags` targets `TagList`, which the model bounds at `@length(min: 1, max: 50)`.
4. Repeat after tagging and fully untagging: `POST /tags?operation=tag-resource` with `{"ResourceARN":"<arn>","Tags":[{"Key":"env","Value":"dev"}]}`, then `POST /tags?operation=untag-resource` with `{"ResourceARN":"<arn>","TagKeys":["env"]}`, then `GET /tags?arn=<arn>` — `{"Tags": []}` again, because services/common/src/chime_tags.rs:221-223 drops the directory entry and `tags_of` then answers an empty vector.
5. Compare src/ops/list_tags_for_resource.rs:194-198 (`tags: Some(tags)`, unconditionally) with src/ops/types/list_tags_for_resource_types.rs:23 (`pub tags: Option<Vec<Tag>>`) and with the crate's own reading of the same constraint at src/ops/create_app_instance.rs:175.
