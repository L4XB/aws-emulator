Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: c83022136d9df639b2160194c136bb1becde8f27

# ListTagsForResource reports an empty `tags` map for an untagged resource while every sibling reader of the same tag store reports the member absent

_Filed: 2027-01-01T14:26:54Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c83022136d9df639b2160194c136bb1becde8f27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegionState::tags_for` is the one lookup this crate reads the tag store through, and it decides the reporting rule for a resource nobody has tagged: it filters an empty entry out and answers `None` — "The tags held for `arn`, absent when none are." Five of its six call sites pass that `Option` straight into the response, so `GetApplication`, `GetComponent`, `GetDatabase`, `ListApplications` and `ListDatabases` all omit the tag member entirely for an untagged resource.

`ListTagsForResource` is the sixth, and it is the only one that undoes the helper's decision: it calls `.unwrap_or_default()` and then wraps the result in `Some(..)`, so an untagged resource is reported as `{"tags": {}}` instead of with the member absent. The two readings of the same fact — "this resource holds no tags" — therefore go out on the wire in two different shapes depending on which call asked, and the handler's own comment is the one that names the siblings it diverges from ("read from the one place every tag of this service is kept (`RegionState::tags_by_arn`, which `RegisterApplication` writes and `GetApplication` / `ListApplications` / `ListDatabases` join on)").

The crate states the general rule for itself too: `tests/all/projected_collection_absence.rs` says a record that holds nothing for an optional collection member "reports it ABSENT rather than as an empty list or map", because "That is what lets a client tell 'nothing is recorded for this' from 'recorded as empty'". `ListTagsForResource` is the one place that conclusion is not drawn, and nothing in the suite pins the empty-map rendering: `tests/all/resource_tags.rs` reads the member through `tag_pairs(reply.member("tags"))`, which yields the same empty set for an absent member as for an empty one, so either rendering passes today.

## Evidence

The rule, stated once, at the one lookup — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2624-2630`:
```
    /// The tags held for `arn`, absent when none are.
    pub fn tags_for(&self, arn: &str) -> Option<HashMap<String, String>> {
        self.tags_by_arn
            .get(arn)
            .filter(|tags| !tags.is_empty())
            .cloned()
    }
```

The one call site that overrides it — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_tags_for_resource.rs:185-194`:
```
        // The whole output is the tag set held for that resource, read from the one place
        // every tag of this service is kept (`RegionState::tags_by_arn`, which
        // `RegisterApplication` writes and `GetApplication` / `ListApplications` /
        // `ListDatabases` join on). A resource nobody has tagged has the EMPTY tag set,
        // which is what it is reported with — nothing is invented for it.
        let tags = region_state
            .tags_for(&input.resource_arn)
            .unwrap_or_default();

        Ok(ListTagsForResourceOutput { tags: Some(tags) })
```

The siblings that keep it, each reading the same store for the same resources:
- `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_application.rs:198-203`:
```
        let tags = region_state.tags_for(&application.arn);

        Ok(GetApplicationOutput {
            application: Some(view),
            tags,
        })
```
- `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_component.rs:191-200`: `let tags = region_state.tags_for(&crate::state::component_arn(...));` → `Ok(GetComponentOutput { component: Some(view), tags })`
- `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_database.rs:215-220`: `let tags = region_state.tags_for(&database.arn);` → `Ok(GetDatabaseOutput { database: Some(view), tags })`
- `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_applications.rs:201`: `.map(|application| application.summary(region_state.tags_for(&application.arn)))`
- `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_databases.rs:212`: `.map(|database| database.summary(region_state.tags_for(&database.arn)))`

The crate's own statement of the absent-vs-empty rule — `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/projected_collection_absence.rs:6-10`:
```
//! RULE under test: every collection member of a record this service projects is optional
//! in the model ... so a record that holds nothing for such a member reports it ABSENT
//! rather than as an empty list or map, and reports exactly the entries it holds when it
//! holds any. That is what lets a client tell "nothing is recorded for this" from
//! "recorded as empty"
```

Test coverage: `tests/all/resource_tags.rs:314-319` asserts only `reported.is_empty()` after `tag_pairs(reply.member("tags"))`, and `tests/all/component_arn_resolution.rs:355-360,525-532,644-648` assert the same "expected an empty tag set" through the same tolerant helper — none of them distinguishes an absent member from an empty map, so neither rendering is pinned.

## Steps to Reproduce

1. POST /register-application with {"ApplicationId":"tags-absent","ApplicationType":"HANA","Instances":["i-0123456789abcdef0"],"Sid":"HDB","SapInstanceNumber":"00","Credentials":[{"DatabaseName":"HDB","CredentialType":"ADMIN","SecretId":"sap/hdb/admin"}]} and carry NO Tags member, so nothing is held for any of its ARNs.
2. Wait out the registration window, then POST /get-database {"ApplicationId":"tags-absent","ComponentId":"HDB-HANA","DatabaseId":"HDB"} — the reply carries no `Tags` member at all (get_database.rs:215 passes `tags_for`'s `None` through).
3. GET /tags/<the same database ARN, URL-encoded> — the reply carries `"tags": {}` (list_tags_for_resource.rs:190-194 turns the same `None` into `Some(empty)`).
4. Observe that the two calls report the identical fact — the database holds no tags — in two different shapes, although `state.rs:2624` states the reporting rule once as "absent when none are" and the other five readers of that helper follow it.
