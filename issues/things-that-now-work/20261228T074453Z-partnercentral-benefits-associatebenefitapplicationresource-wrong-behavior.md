Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: d705df4944a79ee95e3c9ca4f682f587f914427a

# status_conflict_message's census of "every status refusal this service makes" names five of the nine the crate actually builds

_Filed: 2026-12-28T07:44:53Z_
_Operation: AssociateBenefitApplicationResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d705df4944a79ee95e3c9ca4f682f587f914427a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::status_conflict_message` is the single construction every 409 status/state refusal of this service is worded by, and its doc enumerates the call sites it serves: "One construction for every status refusal this service makes (`submitted`, `recalled`, `updated`, `amended`, `canceled`)". The crate builds NINE such refusals, not five: beside the five named, `terminal_change_refusal` is reached with `"associated with an AWS resource"` (AssociateBenefitApplicationResource), `"disassociated from an AWS resource"` (DisassociateBenefitApplicationResource), `"tagged"` (TagResource) and `"untagged"` (UntagResource).

So the census in `state.rs` contradicts the crate's own code and its own tests: `tests/all/application_status_gates.rs` drives `TagResource`/`UntagResource` against every `TERMINAL_STATUSES` value and asserts the answer equals `status_conflict_message(&id, status, action)` with `action` of `"tagged"`/`"untagged"` — two action words the doc says do not exist — while the two association action words appear in no test at all, so nothing outside the handlers pins them.

The defect is the census itself: a maintainer changing the wording of the one construction reads that it serves five call sites on three operations (update/submit/recall/cancel/amend), when it in fact serves nine call sites across nine operations, including the two tagging paths that were added to the gate by the fix for `20261125T222834Z-partnercentral-benefits-tagresource-wrong-behavior` and the two association paths. Every other single-construction doc in this file keeps its census current (`terminal_change_refusal` at state.rs:3576-3580 states the class correctly as "whichever part of that record the change names — its content, its status, the resources it is linked to, or the tag set it carries"), which is exactly the inconsistency: the two docs describing the same refusal disagree about which operations produce it.

## Evidence

The census, services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:3561-3568:
    /// The message a request refused because of the application's STATUS carries: the
    /// application, the status it is in, and the thing that status does not allow — e.g.
    /// ``benefit application benappl-… is IN_REVIEW, so it cannot be updated``.
    ///
    /// One construction for every status refusal this service makes (`submitted`, `recalled`,
    /// `updated`, `amended`, `canceled`), so a client reading a `ConflictException` learns
    /// the current status from any of them in the same words. `action` is the past participle
    /// of the refused change.
    pub fn status_conflict_message(id: &str, status: &str, action: &str) -> String {

Both gates that call it, state.rs:3581-3589 and :3603-3610, pass `action` straight through:
            message: status_conflict_message(&application.id, &application.status, action),

The four action words the census omits — all reaching the same construction:
* src/ops/associate_benefit_application_resource.rs:278-279:
        if let Some(refusal) =
            crate::state::terminal_change_refusal(application, "associated with an AWS resource")
* src/ops/disassociate_benefit_application_resource.rs:222-225:
        if let Some(refusal) = crate::state::terminal_change_refusal(
            application,
            "disassociated from an AWS resource",
        ) {
* src/ops/tag_resource.rs:247:
        if let Some(refusal) = crate::state::terminal_change_refusal(resource, "tagged") {
* src/ops/untag_resource.rs:228:
        if let Some(refusal) = crate::state::terminal_change_refusal(resource, "untagged") {

The five the census does name: src/ops/update_benefit_application.rs:403-407 ("updated"), src/ops/submit_benefit_application.rs:195-199 ("submitted"), src/ops/recall_benefit_application.rs:278-282 ("recalled"), src/ops/cancel_benefit_application.rs:245 ("canceled"), src/ops/amend_benefit_application.rs:944 ("amended").

The sibling doc that states the class correctly — src/state.rs:3576-3580:
    /// A terminal application ([`BenefitApplication::is_terminal`]) accepts no change to its
    /// stored record, whichever part of that record the change names — its content, its status,
    /// the resources it is linked to, or the tag set it carries — so the gate is one
    /// construction every operation that refuses such a change reaches, worded by
    /// [`status_conflict_message`].

Test coverage that proves two of the omitted words are live on the wire — tests/all/application_status_gates.rs:570-595:
        if TERMINAL_STATUSES.contains(status) {
            for (operation, action, body) in [
                ("TagResource", "tagged", &tag_body),
                ("UntagResource", "untagged", &untag_body),
            ] {
                ...
                assert_eq!(
                    message,
                    status_conflict_message(&id, status, action),

The two association words are asserted nowhere: `rg 'associated with an AWS' services/.../tests` returns no match, so only the handlers hold them.

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:3565 and read the parenthetical census of the action words this one construction serves: `submitted`, `recalled`, `updated`, `amended`, `canceled` — five.
2. Enumerate the real call sites: `rg 'terminal_change_refusal\(|status_change_refusal\(' services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops` — it returns nine, in nine different handlers, carrying nine distinct action words.
3. Confirm the four extra words are the ones the census omits: `"associated with an AWS resource"` (associate_benefit_application_resource.rs:279), `"disassociated from an AWS resource"` (disassociate_benefit_application_resource.rs:224), `"tagged"` (tag_resource.rs:247) and `"untagged"` (untag_resource.rs:228); both gates at state.rs:3588 and :3609 word them through `status_conflict_message`.
4. Confirm the crate's own tests already depend on two of them: tests/all/application_status_gates.rs:571-592 drives `TagResource` and `UntagResource` against each `TERMINAL_STATUSES` value and asserts the 409 message equals `status_conflict_message(&id, status, "tagged"/"untagged")`.
5. Confirm the other two are pinned by nothing: `rg 'associated with an AWS' services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/tests` returns no match, so the association refusals' wording lives only in the handlers the census leaves out.
