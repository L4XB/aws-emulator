Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# GetAutomationEvent open-codes the stored-event projection that state.rs says the get operation returns through

_Filed: 2026-12-21T04:10:18Z_
_Operation: GetAutomationEvent | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredEvent::to_automation_event` is this crate's single home for "a stored automation event as the 15 members an event reader reports", and its own doc comment claims BOTH event readers answer through it. `ListAutomationEvents` does. `GetAutomationEvent` does not: its handler builds the identical 15-member projection inline, field by field, from the same `StoredEvent`.

`GetAutomationEventOutput` declares exactly the member set `AutomationEvent` declares (eventId, eventDescription, eventType, eventStatus, eventStatusReason, resourceArn, resourceId, recommendedActionId, accountId, region, ruleId, resourceType, createdTimestamp, completedTimestamp, estimatedMonthlySavings), and each member is filled from the same stored field with the same `Some(...)`/`clone()` reading, so the two copies are the same computation written twice. They can therefore drift: a change to how one member is projected (a member that starts being derived, or that stops being reported unconditionally) reaches `ListAutomationEvents` and leaves `GetAutomationEvent` reporting something else for one and the same event — which is precisely the agreement `tests/all/store_lock_clock_reads.rs` exists to pin ("so they agree about one event at one instant").

The fix is the crate's own convention and changes no response byte: let the handler build `GetAutomationEventOutput` out of `event.to_automation_event()` so the projection has one home, as `StoredRule`/`EnrollmentConfig` already do for their readers (state.rs:1507: "Every `Get`/`List`/`Update` response is built from one of these").

## Evidence

The single home, whose doc names the get operation as one of its callers — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state.rs:2445-2461:

    /// This event as the `AutomationEvent` the list and get operations return.
    pub fn to_automation_event(&self) -> AutomationEvent {
        AutomationEvent {
            event_id: Some(self.event_id.clone()),
            event_description: self.event_description.clone(),
            event_type: Some(self.event_type.clone()),
            event_status: Some(self.event_status.clone()),
            event_status_reason: self.event_status_reason.clone(),
            resource_arn: self.resource_arn.clone(),
            resource_id: self.resource_id.clone(),
            recommended_action_id: self.recommended_action_id.clone(),
            account_id: Some(self.account_id.clone()),
            region: self.region.clone(),
            rule_id: self.rule_id.clone(),
            resource_type: Some(self.resource_type.clone()),
            created_timestamp: Some(self.created_timestamp),
            ...

The only caller is the LIST operation — src/ops/list_automation_events.rs:278:

                    .map(|(position, event)| (position, event.to_automation_event())),

(`grep -n 'to_automation_event('` over the crate matches exactly those two lines: the definition at state.rs:2446 and that one call site.)

The second copy, in the GET operation — src/ops/get_automation_event.rs:223-239:

        Ok(GetAutomationEventOutput {
            event_id: Some(event.event_id.clone()),
            event_description: event.event_description.clone(),
            event_type: Some(event.event_type.clone()),
            event_status: Some(event.event_status.clone()),
            event_status_reason: event.event_status_reason.clone(),
            resource_arn: event.resource_arn.clone(),
            resource_id: event.resource_id.clone(),
            recommended_action_id: event.recommended_action_id.clone(),
            account_id: Some(event.account_id.clone()),
            region: event.region.clone(),
            rule_id: event.rule_id.clone(),
            resource_type: Some(event.resource_type.clone()),
            created_timestamp: Some(event.created_timestamp),
            completed_timestamp: event.completed_timestamp,
            estimated_monthly_savings: event.estimated_monthly_savings.clone(),
        })

The member sets are identical, so nothing about the output shape forces a second copy — OPERATIONS.md:65 lists GetAutomationEvent's output as the same fifteen members `smithy_query(query="shape",shape="AutomationEvent")` declares.

The crate states the single-home rule for the sibling stored types — state.rs:1507-1508:

    /// An automation rule as stored. Every `Get`/`List`/`Update` response is built
    /// from one of these, never from the request that created it.

Test coverage that must stay unchanged (and that pins both readers agreeing):
* tests/all/automation_event_and_tagging.rs:231-254 — "The event reads back with the action's own resource data", asserting GetAutomationEvent's projection member by member;
* tests/all/automation_events.rs:252-253 `every_stored_event_is_reported_from_state` — the list projection;
* tests/all/store_lock_clock_reads.rs:358-368 `every_event_reader_reports_the_status_the_store_holds_when_it_looks` — "Every operation that reports an automation event ... so they agree about one event at one instant", driving GetAutomationEvent and ListAutomationEvents over one store.

## Steps to Reproduce

1. grep -n 'to_automation_event(' over services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice: the only call site is src/ops/list_automation_events.rs:278, although state.rs:2445 documents the helper as what "the list and get operations return".
2. Open src/ops/get_automation_event.rs:223-239 and compare it line for line with src/state.rs:2446-2461: the same fifteen stored fields are projected with the same readings into a member-identical output shape.
3. Change one member's projection in `StoredEvent::to_automation_event` (for example report `region` only when the event records one): `ListAutomationEvents` changes and `GetAutomationEvent` does not, so the two readers report one event differently — the agreement tests/all/store_lock_clock_reads.rs:358-368 asserts.
