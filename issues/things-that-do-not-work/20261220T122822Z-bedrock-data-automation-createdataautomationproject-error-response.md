Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: efb1430543c6beccd2195e0c9c2302f1547ae3f7

# Project create/update resolve a cross-Region libraryArn as a missing library instead of taking the crate's own region-admission check

_Filed: 2026-12-20T12:28:22Z_
_Operation: CreateDataAutomationProject | Class: error-response_

> _Note: this issue was identified against the code base at commit `efb1430543c6beccd2195e0c9c2302f1547ae3f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::library_arn` is the crate's single home for the `DataAutomationLibraryArn` admission rule: a well-formed library ARN naming a Region other than the one the request was signed for addresses nothing this endpoint serves, and is refused with WRONG_REGION_MESSAGE BEFORE any lookup — explicitly "never answered as a resource that happens to be missing". Its own header says the check covers "every operation that resolves one", including "the one bound in a request BODY, the project listing's `libraryFilter`", so that "one input member has one admission rule wherever it is bound".

`CreateDataAutomationProject` and `UpdateDataAutomationProject` resolve the SAME modelled shape — `DataAutomationLibraryItem$libraryArn` targets `DataAutomationLibraryArn`, exactly as `DataAutomationLibraryFilter$libraryArn` does — through `store.unresolved_reference_refusal(..)`, which goes straight to `live_library` with no call to `library_arn::region_refusal`. So a project configuration naming a library of another Region is answered with the store's sentence for an unresolved library ("The specified library Arn not found.") rather than with the input-admission sentence, which is precisely the answer the rule says must never be given for that condition — a client reads it as "create it, or treat it as deleted" and retries.

The gap is one skipped call to a helper this crate already has and that a sibling handler on the identical shape already makes.

## Evidence

The rule and its stated scope — `src/state/library_arn.rs:3-14` and `:21-25`:
```
//! Which `DataAutomationLibraryArn` this service ADMITS: the check every operation that
//! resolves one takes on its input, before it looks the library up.
...
//! refused with the modelled `ValidationException` (HTTP 400, ...) and [`WRONG_REGION_MESSAGE`], decided BEFORE the
//! lookup — never answered as a resource that happens to be missing, which a client reads as
//! "create it, or treat it as deleted" and retries.
...
//! It covers the `libraryArn` of every operation that resolves one — the library's own read,
//! update and delete, the ingestion-job surface underneath it
//! (`/data-automation-libraries/{libraryArn}/…`), and the one bound in a request BODY, the
//! project listing's `libraryFilter` — so one input member has one admission rule wherever it
//! is bound, whether the model binds it to the URI or to a filter structure.
```

The sibling that DOES take it on a body-bound occurrence — `src/ops/list_data_automation_projects.rs:188-196`:
```
        if let Some(filter) = input.library_filter.as_ref() {
            if let Some(refusal) =
                crate::state::library_arn::region_refusal(ctx, &filter.library_arn)
            {
                return Err(
                    ListDataAutomationProjectsErrorModeled::ValidationException(refusal).into(),
                );
```

The path that skips it — `src/ops/create_data_automation_project.rs:239-247` (and the identical call at `src/ops/update_data_automation_project.rs:205-213`):
```
        if let Some(refusal) = store.unresolved_reference_refusal(
            input.custom_output_configuration.as_ref(),
            input.data_automation_library_configuration.as_ref(),
            at,
        ) {
```
which resolves the library straight against the store — `src/state/project_references.rs:107-113`:
```
        let unknown_library = library_references(library_configuration)
            .any(|item| self.live_library(&item.library_arn, now).is_none());
        if unknown_library {
            return Some(ValidationException {
                message: Some(super::LIBRARY_ARN_NOT_FOUND_MESSAGE.to_string()),
```

The two members are the same modelled shape — `smithy_query(query="shape", shape="DataAutomationLibraryItem,DataAutomationLibraryFilter")`:
```
"DataAutomationLibraryItem": {"members": {"libraryArn": {"target": "DataAutomationLibraryArn", ...}}}
"DataAutomationLibraryFilter": {"members": {"libraryArn": {"target": "DataAutomationLibraryArn", ...}}}
```

Existing coverage of the rule on the paths that do take it: `tests/all/library_arn_region_admission.rs` (library read/update/delete, the ingestion-job surface, and the project listing's libraryFilter) — the project write paths are absent from it.

## Steps to Reproduce

1. Sign requests for us-east-1 and CreateDataAutomationLibrary; note the libraryArn it mints.
2. Hand-build a library ARN of another Region, e.g. arn:aws:bedrock:eu-west-1:000000000000:data-automation-library/abcdefabcdef (inside the modelled @pattern).
3. Still signed for us-east-1, call ListDataAutomationProjects with libraryFilter.libraryArn set to that ARN: 400 ValidationException with "The provided ARN is invalid for the service region".
4. Call CreateDataAutomationProject with dataAutomationLibraryConfiguration.libraries[0].libraryArn set to the SAME ARN: 400 ValidationException with "The specified library Arn not found." — the store's missing-resource sentence for a condition the crate's own rule says must never be reported as a missing resource.
5. Repeat step 4 against UpdateDataAutomationProject for the same answer.
