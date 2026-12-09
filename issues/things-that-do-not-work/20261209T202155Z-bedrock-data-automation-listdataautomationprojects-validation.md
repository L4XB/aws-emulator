Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# libraryFilter is never resolved against the libraries this crate now stores, on a justification the crate contradicts

_Filed: 2026-12-09T20:21:55Z_
_Operation: ListDataAutomationProjects | Class: validation_

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListDataAutomationProjects` resolves its `blueprintFilter` against the store and refuses a filter naming a blueprint the store can tell does not exist with the modelled `ResourceNotFoundException` (404). The sibling `libraryFilter`, two statements later in the SAME handler, is never resolved at all: a filter naming a `libraryArn` no library of this store is held under narrows the page to nothing and answers 200.

The code's stated justification for that asymmetry is stale: the comment says "This emulator stores no library RESOURCE yet", but this crate HAS held a library resource since `CreateDataAutomationLibrary` was implemented — `state.rs` keeps `libraries: HashMap<String, DataAutomationLibraryRecord>`, the create inserts into it, and `library_deletion::live_library` is the crate's own single-homed "does this library exist as of now" lookup that eight other operations take. So the premise the branch rests on ("absence of the library here is no evidence that it does not exist") is false in this crate today, and the operation does model `ResourceNotFoundException`, which is exactly what the blueprint half of the same handler uses for the same situation.

Consequence: a caller that filters a project listing by a library ARN it mistyped, or by one whose `DeleteDataAutomationLibrary` has already settled, gets a successful empty page instead of being told the referenced resource is not there — while the identical mistake on `blueprintFilter` is refused 404.

## Evidence

Stale justification and unresolved filter — `src/ops/list_data_automation_projects.rs:221-225`:
```
        // `libraryFilter` narrows the listing the same way, to the projects whose
        // stored library configuration references one Data Automation library. This
        // emulator stores no library RESOURCE yet, so absence of the library here is
        // no evidence that it does not exist and the filter only narrows.
        let library_filter = input.library_filter.as_ref();
```
The sibling filter in the same handler DOES resolve its reference — `src/ops/list_data_automation_projects.rs:197-218`:
```
        // `blueprintFilter` narrows the listing to the projects that reference one
        // blueprint, so a filter naming a blueprint this store can tell does not
        // exist references a resource that is not there: the modeled 404, never a
        // page that answers as if the filter had simply matched nothing.
...
            if store
                .names_unknown_blueprint(&filter.blueprint_arn, filter.blueprint_stage.as_deref())
            {
                return Err(
                    ListDataAutomationProjectsErrorModeled::ResourceNotFoundException(
```
The crate DOES store libraries — `src/state.rs:956-957`:
```
    /// Every stored DataAutomationLibrary, keyed by its ARN.
    pub libraries: HashMap<String, DataAutomationLibraryRecord>,
```
inserted by `src/ops/create_data_automation_library.rs:253`: `store.libraries.insert(arn.clone(), record);`
and the existence helper the rest of the crate uses — `src/state/library_deletion.rs:165-175`:
```
    /// The library `library_arn` names as of `now`, once every removal the clock has made
    /// due is materialised — the ONE lookup every operation that resolves a `libraryArn`
    /// takes, so a library whose deletion has settled resolves to nothing on every path.
    pub fn live_library(
```
Test coverage: `tests/all/data_automation_project_listing.rs:640-688` pins the 404 for an unresolvable `blueprintFilter`; `tests/all/data_automation_project_listing.rs:691-767` (`the_library_filter_selects_the_projects_that_reference_that_library`) exercises `libraryFilter` with ARNs no `CreateDataAutomationLibrary` ever minted and asserts 200, so a fix has to stage real libraries in those rows.

## Steps to Reproduce

1. Boot the emulator and call `CreateDataAutomationProject` with a `dataAutomationLibraryConfiguration.libraries` entry naming library ARN L (any value satisfying the modelled pattern).
2. `POST /data-automation-projects/` with body `{"blueprintFilter": {"blueprintArn": "arn:aws:bedrock:us-east-1:123456789012:blueprint/aaaabbbbcccc"}}` — observe 404 ResourceNotFoundException for the unresolvable blueprint reference.
3. `POST /data-automation-projects/` with body `{"libraryFilter": {"libraryArn": "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/000000000000"}}`, an ARN no `CreateDataAutomationLibrary` ever minted — observe 200 with an empty `projects` page instead of the same refusal class.
4. Repeat step 3 with a library ARN that WAS created and then deleted long enough ago for `DeleteDataAutomationLibrary`'s removal to have settled: still 200 with an empty page, although `GetDataAutomationLibrary` on that ARN answers 404.
