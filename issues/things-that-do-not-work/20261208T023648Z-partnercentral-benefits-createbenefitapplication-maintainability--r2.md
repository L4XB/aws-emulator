Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: fd94dba2b3d7d649818ddda85438de726d373492

# The create builds the stored attachment list itself instead of the one merge the crate documents for every write of that list

_Filed: 2026-12-08T02:36:48Z_
_Operation: CreateBenefitApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `fd94dba2b3d7d649818ddda85438de726d373492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states that the supplied-`FileInput`-list-to-stored-`FileDetail`-list write is ONE function, `state::merged_file_details`, and both write paths that have to carry upload facts forward (the update and the amendment) say so explicitly. `CreateBenefitApplication` is the third path that writes the same stored member, and it does not reach that function: it maps `state::file_detail` over the supplied list inline, re-implementing the same rule (every supplied entry becomes a stored `FileDetail` whose `FileName`/`FileType` follow the URI and whose `CreatedBy`/`CreatedAt` are this caller and this instant).

The two copies agree TODAY only because a freshly created application carries no attachments, so `merged_file_details`'s carry-forward branch is never taken on the create path — `merged_file_details(&[], supplied, principal, now)` produces exactly what the create's inline map produces, element for element. That is precisely what makes the duplication a drift risk rather than a behavioural difference: any future change to how a supplied `FileInput` becomes a stored `FileDetail` (another derived member, another bound, another rule about the upload facts) has to be made in two places, and the amendment's claim that the merge is "the ONE merge every write of the list goes through" is already false for the create.

The fix is behaviour-preserving: have the create call the same `state::merged_file_details` against the empty list it starts from, so one rule has one implementation. Every response and every existing test stays as it is.

## Evidence

The create re-implements the list write inline — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops/create_benefit_application.rs:542-547:
            file_details: input
                .file_details
                .unwrap_or_default()
                .iter()
                .map(|file| crate::state::file_detail(file, &principal, now))
                .collect(),

The crate's own single construction for that write — src/state.rs:3091 (doc) and src/state.rs:3112-3131 (code):
    /// The `FileDetail` list an application holds once a write supplies `supplied`.
    ...
    pub fn merged_file_details(
        stored: &[FileDetail],
        supplied: &[FileInput],
        created_by: &str,
        now_millis: i64,
    ) -> Vec<FileDetail> {
        ...
            let detail = file_detail(input, created_by, now_millis);

The amendment states the rule the create breaks — src/ops/amend_benefit_application.rs:1001-1018:
        // The attachment list this request writes goes through the ONE merge every write of
        // the list goes through ([`crate::state::merged_file_details`]), ONCE, against the
        // list as it stood when the request ARRIVED: `FileName` and `FileType` follow the
        // URI, exactly as they do for an attachment the create or the update stored
        // ([`crate::state::file_detail`]) ...
        amended.file_details = crate::state::merged_file_details(
            &application.file_details,
            &amended.file_details.iter().map(file_input).collect::<Vec<_>>(),
            &principal,
            now,
        );

and the update reaches the same function — src/ops/update_benefit_application.rs:501-507:
            if !crate::state::same_file_details(&application.file_details, &files) {
                application.file_details = crate::state::merged_file_details(
                    &application.file_details,
                    &files,
                    &principal,
                    now,
                );

Test coverage that pins the create's stored attachments and must stay green and unchanged: tests/all/file_upload_facts.rs:129 (`seed`, which creates a draft carrying files and reads them back), tests/all/file_upload_facts.rs:179 `an_update_keeps_the_upload_facts_of_the_files_already_attached` (created by one caller, updated by another, asserting `CreatedBy`/`CreatedAt` per entry — file_upload_facts.rs:315-344), and tests/all/file_upload_facts.rs:453 `the_attachment_list_carries_its_modelled_element_bound`, which exercises "Both paths that supply the list — the create and the update" (file_upload_facts.rs:446-451).

## Steps to Reproduce

1. Read src/ops/create_benefit_application.rs:542-547 and note the stored `FileDetail` list is built by mapping `state::file_detail` over the supplied `FileDetails` inline.
2. Read src/state.rs:3091-3142 and note `state::merged_file_details` is documented as "The `FileDetail` list an application holds once a write supplies `supplied`" and performs the same `file_detail` derivation for every supplied entry.
3. Read src/ops/amend_benefit_application.rs:1001-1018 and src/ops/update_benefit_application.rs:501-507: both route their write of the same stored member through `merged_file_details`, the amendment calling it "the ONE merge every write of the list goes through" — a claim the create contradicts.
4. Confirm the duplication is behaviour-identical today: on the create path the stored list is empty, so `merged_file_details`'s `already_attached` index (src/state.rs:3118-3124) is empty and every supplied entry falls to `None => detail` (src/state.rs:3138), i.e. exactly `file_detail(input, &principal, now)` — the create's inline map.
5. Run tests/all/file_upload_facts.rs: it covers the create's stored attachments, the update's merge and the shared element bound, so the consolidation is verifiable against existing coverage with no response or test change.
