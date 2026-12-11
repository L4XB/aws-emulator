Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: bb8427455d637c03c663d653cec666d6857026d8

# ListBlueprints never resolves the blueprintArn it is handed, so an ARN naming no blueprint answers a 200 empty page instead of the crate's own 404

_Filed: 2026-12-11T06:21:27Z_
_Operation: ListBlueprints | Class: validation_

> _Note: this issue was identified against the code base at commit `bb8427455d637c03c663d653cec666d6857026d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListBlueprints` accepts an optional `blueprintArn` and uses it only as an equality filter over the stored records: an ARN this store holds no blueprint under matches nothing and the call answers `200` with an empty `blueprints` page.

That contradicts the rule this crate states for exactly this situation, and it is the ONLY blueprint-resolving path in the crate that does not state it:

* `crate::state::BLUEPRINT_ARN_NOT_FOUND_MESSAGE` documents itself as what the service answers "when an ARN it was handed names no BLUEPRINT this store holds — whichever operation was handed it, and whether it named the blueprint directly (`blueprintArn`) or by reference from a filter or a submission", "because every operation of this service that resolves a blueprint states the same refusal". `ListBlueprints` is handed a `blueprintArn` DIRECTLY and states nothing.
* the crate already holds the helper for the decision, `ServiceState::names_unknown_blueprint(blueprint_arn, stage)`, written precisely so a public (`aws`-account) catalog ARN is NOT refused while an account-owned ARN the store does not hold IS. `ListDataAutomationProjects` calls it for its `blueprintFilter` and answers the modelled 404.
* `ListBlueprints` itself refuses an unresolvable `projectFilter` with the modelled 404 ("the modeled 404, never a silently unfiltered page"), so the two references of the same handler are read two different ways.

`ListBlueprints` declares `ResourceNotFoundException (HTTP 404)` (OPERATIONS.md:133), so the refusal class is available to it. Consequence: a caller that mistypes a blueprint ARN, or lists by the ARN of a blueprint `DeleteBlueprint` has already released, is told the account simply holds no such blueprint rather than that the resource it named is not there — while the identical mistake on `ListDataAutomationProjects$blueprintFilter.blueprintArn` is refused 404.

## Evidence

The filter, with no resolution at all — `src/ops/list_blueprints.rs:238-243`:
```
                .filter(|record| {
                    input
                        .blueprint_arn
                        .as_deref()
                        .is_none_or(|arn| arn == record.blueprint_arn)
                })
```
The rule the crate states for an ARN naming no blueprint — `src/state.rs:237-246`:
```
/// What this service answers when an ARN it was handed names no BLUEPRINT this store
/// holds — whichever operation was handed it, and whether it named the blueprint
/// directly (`blueprintArn`) or by reference from a filter or a submission.
...
/// because every operation of this service that resolves a blueprint states the same
/// refusal, and two copies of a fixed sentence are two sentences waiting to drift.
pub const BLUEPRINT_ARN_NOT_FOUND_MESSAGE: &str = "Blueprint Arn not found.";
```
The helper this path skips — `src/state.rs:1043-1061`:
```
    /// Whether this store can tell that the submission's blueprint reference names NO
    /// blueprint of this account: either nothing is stored under `blueprint_arn`, or
    /// what is stored does not exist at the `stage` the submission selected
...
    pub fn names_unknown_blueprint(&self, blueprint_arn: &str, stage: Option<&str>) -> bool {
```
The sibling handler that calls it and answers the 404 — `src/ops/list_data_automation_projects.rs:197-218`:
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
The SAME handler refuses its other reference — `src/ops/list_blueprints.rs:166-170` and `183-193`:
```
        // `projectFilter` narrows the listing to the blueprints a Data Automation
        // project references: a filter that names a project this store does not hold
        // ... references a resource that does not
        // exist — the modeled 404, never a silently unfiltered page.
...
                    .ok_or_else(|| {
                        ListBlueprintsError::Modeled(
                            ListBlueprintsErrorModeled::ResourceNotFoundException(
```
The operation models the class — `OPERATIONS.md:133`: "**Errors:** `AccessDeniedException (HTTP 403)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, …".

Test coverage: `tests/all/blueprint_lifecycle.rs:751-767` pins the filter only for ARNs that DO exist ("// `blueprintArn` narrows the listing to one blueprint." … "the blueprintArn filter must select exactly one") — no row covers an ARN the store holds no blueprint under, so nothing pins today's empty page. `tests/all/data_automation_project_listing.rs:640-688` pins the 404 the sibling gives for an unresolvable blueprint reference.

## Steps to Reproduce

1. Boot the emulator and `PUT /blueprints/` (CreateBlueprint) once so the store holds at least one blueprint.
2. `POST /blueprints/` with body `{"blueprintArn": "arn:aws:bedrock:us-east-1:123456789012:blueprint/aaaabbbbcccc"}` — an account-owned ARN no CreateBlueprint ever minted. Observe `200` with `"blueprints": []`.
3. `POST /data-automation-projects/` with body `{"blueprintFilter": {"blueprintArn": "arn:aws:bedrock:us-east-1:123456789012:blueprint/aaaabbbbcccc"}}` — observe `404 ResourceNotFoundException` with "Blueprint Arn not found." for the same unresolvable ARN.
4. `POST /blueprints/{blueprintArn}/` (GetBlueprint) with that same ARN — observe the same 404, confirming every other blueprint-resolving door states the refusal that step 2 does not.
