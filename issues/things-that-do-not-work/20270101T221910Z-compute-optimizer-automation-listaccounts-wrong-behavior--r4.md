Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: f71cdd21e7f52cd113df44810093bdd092e900ed

# The reporting-writes census claims to be "every reporting operation that observes the organization" but holds six of the nine, and the crate's other census of the same fact lists all nine

_Filed: 2027-01-01T22:19:10Z_
_Operation: ListAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f71cdd21e7f52cd113df44810093bdd092e900ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps TWO censuses of which operations observe the organization (and therefore perform the owed `apply_organization_enrollment_configurations` write), and they disagree.

`tests/all/reporting_reads_write_only_what_is_owed.rs` is the one suite that pins the rule "a reporting operation ... writes only what that store already owed ... So every reporting call leaves the next caller exactly what it read itself, and nothing is advanced BECAUSE something was read", and its unique half is the byte-for-byte `store_snapshot` comparison over a repeated call ("a reporting call writes only what was already owed, so {} must leave the store exactly as the call before it did"). Its header states its table is complete and enumerates it: "every reporting operation of this service that observes the organization (the event listing, the enrollment reader, the organizational-unit listing, both rule previews and the recommended-action summaries)" — six operations, and the `rows()` table under it holds exactly those six plus two non-observing controls.

The crate's OWN other census of the same fact, `tests/all/observation_applies_both_halves_of_a_configuration.rs`, marks three more reporting operations `observes_the_organization: true`: `ListAccounts`, `ListRecommendedActions` and `ListAutomationEventSummaries`. The handlers agree with the second census: each of those three calls `crate::state::ObservedOrganization::observe(&*self.engine)`, the call the crate itself describes as "the brief write it makes" and whose body takes `state.lock()` and runs `apply_organization_enrollment_configurations(..)`.

So the rule `reporting_reads_write_only_what_is_owed.rs` exists to hold — that a reporting call makes the owed write AND NO OTHER, and that a second identical call changes nothing — is asserted for six of the nine reporting operations that make that write. No other suite asserts it for the three omitted ones: `observation_applies_both_halves_of_a_configuration.rs` compares only the five fields of its `Watched` struct, never the whole-store snapshot, which is exactly the half the omitted suite is for.

Two further inconsistencies of the same census sit beside it:

* the same header names "the two readers that observe nothing and so really do write nothing — the stored-configuration listing and the tag reader", while `GetAutomationRule` and `ListAutomationRules` are two more readers of this crate that observe nothing and write nothing (neither calls `observe`, and both take an immutable guard), so the family it calls "the two" has four members;
* `src/ops/list_automation_event_summaries.rs` — one of the three operations the census omits — states in its own header that the status settlement is its ONLY write ("this handler only READS what the store holds apart from materialising the status transitions the clock has already made due, which `ListAutomationEvents` and `GetAutomationEvent` materialise too"), while its `handle` calls `observe` at line 291. Its sibling over the same store, `list_automation_events.rs:13-22`, acknowledges BOTH writes; `GetAutomationEvent`, which the summaries header groups itself with, really does make only the settlement write.

## Evidence

The completeness claim — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/reporting_reads_write_only_what_is_owed.rs:16-22:

```
//! The rows span what the rule generalises over: every reporting operation of
//! this service that observes the organization (the event listing, the enrollment
//! reader, the organizational-unit listing, both rule previews and the
//! recommended-action summaries), beside the two readers that observe nothing and
//! so really do write nothing — the stored-configuration listing and the tag
//! reader — and, for the second write the event listing performs, a transition
//! the clock has already made due against one it has not.
```

and the table it introduces, reporting_reads_write_only_what_is_owed.rs:76-78:

```
/// Every reporting operation of this service, with the two that observe nothing
/// as the standing control.
fn rows() -> Vec<Row> {
```

whose eight rows are `ListAutomationEvents` (:82), `GetEnrollmentConfiguration` (:88), `ListOrganizationalUnits` (:94), `ListAutomationRulePreview` (:100), `ListAutomationRulePreviewSummaries` (:106), `ListRecommendedActionSummaries` (:112), `ListOrganizationEnrollmentConfigurations` (:120, `observes_the_organization: false`) and `ListTagsForResource` (:128, `false`).

The crate's other census of the same fact — tests/all/observation_applies_both_halves_of_a_configuration.rs:160-165, :172-177, :190-195:

```
        Row {
            case: "list-accounts",
            operation: "ListAccounts",
            request: |_| json!({}),
            observes_the_organization: true,
        },
...
        Row {
            case: "list-recommended-actions",
            operation: "ListRecommendedActions",
            request: |_| json!({}),
            observes_the_organization: true,
        },
...
        Row {
            case: "list-automation-event-summaries",
            operation: "ListAutomationEventSummaries",
            request: |_| json!({}),
            observes_the_organization: true,
        },
```

The three handlers really do observe:

  src/ops/list_accounts.rs:225-226 —
    `let crate::state::ObservedOrganization { hierarchy, opt_ins } =`
    `    crate::state::ObservedOrganization::observe(&*self.engine);`
  src/ops/list_recommended_actions.rs:265 —
    `let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;`
  src/ops/list_automation_event_summaries.rs:291 —
    `let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;`

What that call is documented to do, src/state/observed_organization.rs:59-61:

```
    /// Called BEFORE a handler takes this service's own store lock, like the two
    /// snapshot reads it is built from, so no call holds two stores at once and
    /// the brief write it makes is over before the handler's own guard exists.
```

and its body, src/state/observed_organization.rs:68-72:

```
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
```

The assertion that is unique to the omitted suite — reporting_reads_write_only_what_is_owed.rs:282-290:

```
        let settled = store_snapshot(&engine);
        call_ok(&router, row.operation, &(row.request)(&rule_arn), case).await;
        let again = store_snapshot(&engine);
        assert_eq!(
            again, settled,
            "case {case:?}: a reporting call writes only what was already owed, so {} must leave \
             the store exactly as the call before it did",
            row.operation
        );
```

No equivalent exists for the three omitted operations: observation_applies_both_halves_of_a_configuration.rs:354-365 compares only the five members of `Watched` (`covered_mode`, `covered_status`, `eligible_status`, `eligible_inventory`, `uncovered_mode`, defined at :222-239), never a whole-store snapshot, and it never issues a second identical call.

The second, narrower contradiction — src/ops/list_automation_event_summaries.rs:30-34:

```
//! inside the retrieval window are summarised ("Only events created within the
//! past year will be included in the summary"), and this handler only READS
//! what the store holds apart from materialising the status transitions the
//! clock has already made due, which `ListAutomationEvents` and
//! `GetAutomationEvent` materialise too.
```

against the sibling that states it correctly, src/ops/list_automation_events.rs:13-22:

```
//! A REPORTING operation: nothing it answers with is taken from the request, and the
//! only writes it makes are the ones this service's store already owed at the instant
//! the call observes it — the event status transitions that have fallen due
//! (`crate::state::EventSelection::events_positioned`, through
//! `crate::state::…::settle_due`) and the stored organization enrollment
//! configurations brought up to date with the organization and the opt-ins as they
//! stand ([`crate::state::ObservedOrganization::observe`]).
```

(`GetAutomationEvent`, which the summaries header groups itself with, calls no `observe` — src/ops/get_automation_event.rs:195-217 takes the store lock and only calls `guard.events.retrievable_mut(..)`.)

The "two readers that observe nothing" half is short as well: `src/ops/get_automation_rule.rs:198-212` and `src/ops/list_automation_rules.rs:218-253` each take `let guard = state.lock();` (immutable), call no `observe` and write nothing, so four readers of this crate satisfy that description, not two.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/reporting_reads_write_only_what_is_owed.rs:16-22 — the header states the rows are "every reporting operation of this service that observes the organization" and names six of them.
2. Read the table it introduces at reporting_reads_write_only_what_is_owed.rs:78-133: eight rows, six with `observes_the_organization: true`.
3. Read the crate's other census at tests/all/observation_applies_both_halves_of_a_configuration.rs:160-165, :172-177 and :190-195 — `ListAccounts`, `ListRecommendedActions` and `ListAutomationEventSummaries` are each marked `observes_the_organization: true` there.
4. Confirm against the handlers: src/ops/list_accounts.rs:225-226, src/ops/list_recommended_actions.rs:265 and src/ops/list_automation_event_summaries.rs:291 each call `crate::state::ObservedOrganization::observe(&*self.engine)`.
5. Follow that call to src/state/observed_organization.rs:65-74: it takes `state.lock()` and runs `apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now())`, described at :61 as "the brief write it makes".
6. Search for the assertion unique to the omitted suite — the repeated call plus `store_snapshot` equality at reporting_reads_write_only_what_is_owed.rs:282-290 — and confirm no case anywhere makes it for ListAccounts, ListRecommendedActions or ListAutomationEventSummaries (observation_applies_both_halves_of_a_configuration.rs:354-365 compares only the five `Watched` fields and issues no second call).
7. Read src/ops/list_automation_event_summaries.rs:30-34 ("this handler only READS what the store holds apart from materialising the status transitions the clock has already made due") beside its own `observe` call at :291, and beside src/ops/list_automation_events.rs:13-22, which states both writes for the same store.
8. Read src/ops/get_automation_rule.rs:198-212 and src/ops/list_automation_rules.rs:218-253: two further readers that call no `observe` and write nothing, so "the two readers that observe nothing" names four.
