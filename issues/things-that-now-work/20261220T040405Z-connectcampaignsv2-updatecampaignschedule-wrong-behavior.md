Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 782e31ec3471c2bffaa4b7b745e7d12edf7b94d1

# The campaign state-gate census contradicts its own rows (one refusal for all) and drives 10 of the 15 state-gated operations, omitting the second dialling path and four configuration writers

_Filed: 2026-12-20T04:04:05Z_
_Operation: UpdateCampaignSchedule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `782e31ec3471c2bffaa4b7b745e7d12edf7b94d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/campaign_schedule_completion.rs` is this crate's home for the rule "a campaign's state is owed to the CLOCK as well as to the lifecycle calls", and its last case — `a_campaign_past_its_window_refuses_every_state_gated_operation` — is the crate's census of WHICH operations that gate covers. Its doc makes two claims, and the file's own code breaks both.

1. The doc says every gated operation refuses a campaign past its window "with HTTP 409 `InvalidCampaignStateException` naming `Completed`". The same file's `StateRefusal` type (:238-252) states the opposite — two refusals, `ConflictException` for a campaign ACTION (a lifecycle transition or a batch of outbound requests) and `InvalidCampaignStateException` for a CONFIGURATION change — and five of the case's own ten rows carry `refusal: StateRefusal::Conflict`, which `assert_state_refusal` (:263-277) asserts as `ConflictException` with no `state` member at all. The module header (:16-22) also states the split correctly. So the one sentence a reader of this census reads first is contradicted by the rows under it, by the enum beside it and by the header above it.

2. The doc says "The rows are the gated operations themselves — the dialling path, the configuration path and every lifecycle action." There are fifteen state-gated operations in this crate: four lifecycle actions through `act_on_campaign`, nine configuration writers through `configurable_campaign`, and TWO dialling paths through `dialable_campaign`. The table holds ten rows. Omitted are `PutProfileOutboundRequestBatch` (the other dialling path, gated by the very same `dialable_campaign` and refusing with the very same `ConflictException`) and four of the nine configuration writers: `UpdateCampaignSchedule`, `UpdateCampaignSource`, `UpdateCampaignEntryLimits` and `DeleteCampaignEntryLimits`. `UpdateCampaignSchedule` is the starkest omission, because the schedule it writes is the very window this whole suite derives the state from: the one operation that can move a campaign into `Completed` by writing a closed window is not driven against its own gate here.

There is no wire-visible divergence today — the handlers do apply the gate, and the refusals are asserted elsewhere (`campaign_configuration_is_one_rule.rs:1199-1201` for the nine configuration writers, `outbound_batch_is_one_rule.rs:205-207` for both dial batches) — which is why this is LOW. The defect is that the crate's named census for this rule states a completeness it does not have and a refusal its own rows deny, so the file that exists to leave no state-gated operation unassigned cannot be trusted to show one going missing. The fix is to correct the doc to the split `StateRefusal` already states and to add the five missing rows (`PutProfileOutboundRequestBatch` with `StateRefusal::Conflict`; `UpdateCampaignSchedule`, `UpdateCampaignSource`, `UpdateCampaignEntryLimits`, `DeleteCampaignEntryLimits` with `StateRefusal::CampaignState`). No handler, response or existing assertion changes.

## Evidence

The census's claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_schedule_completion.rs:562-568:

```
/// Every operation gated on a campaign's state judges the clock-derived one: a
/// campaign whose run window has closed refuses each of them with HTTP 409
/// `InvalidCampaignStateException` naming `Completed`, while the same campaign with an
/// open window takes them all.
///
/// The rows are the gated operations themselves — the dialling path, the
/// configuration path and every lifecycle action.
#[tokio::test]
async fn a_campaign_past_its_window_refuses_every_state_gated_operation() {
```

The same file saying the refusal is NOT one error — campaign_schedule_completion.rs:238-252:

```
/// Which refusal a state gate answers with.
///
/// The two gates are different rules, and the model gives each operation the error for
/// the rule it applies: a campaign ACTION the state does not permit — a lifecycle
/// transition, a batch of outbound requests — is a conflict with the current state of
/// the resource, while a CONFIGURATION change to a campaign that will never run again
/// is the campaign-state error whose `state` member carries that state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StateRefusal {
    /// HTTP 409 `ConflictException`, whose message names the campaign and the state it
    /// is at in upper case.
    Conflict,
    /// HTTP 409 `InvalidCampaignStateException`, whose `state` member names the state.
    CampaignState,
}
```

and five of the case's own rows asserting exactly that other error (campaign_schedule_completion.rs:576-663): `PutOutboundRequestBatch` (:578-583, `refusal: StateRefusal::Conflict`), `StartCampaign` (:636-642), `PauseCampaign` (:643-649), `ResumeCampaign` (:650-656), `StopCampaign` (:657-663) — each driven through `assert_state_refusal(*refusal, ...)` at :708, whose `Conflict` arm asserts `error_code(response).ends_with("ConflictException")` (:264-268) and never looks at a `state` member.

The ten rows the table holds (campaign_schedule_completion.rs:576-664, the whole slice the loop at :666-673 drives): `PutOutboundRequestBatch`, `UpdateCampaignCommunicationLimits`, `UpdateCampaignCommunicationTime`, `DeleteCampaignCommunicationLimits`, `DeleteCampaignCommunicationTime`, `UpdateCampaignFlowAssociation`, `StartCampaign`, `PauseCampaign`, `ResumeCampaign`, `StopCampaign`.

The fifteen operations actually gated — `grep -n 'configurable_campaign(\|dialable_campaign(\|act_on_campaign(' src/ops/*.rs`:

```
src/ops/update_campaign_source.rs:229:         let campaign = match store.configurable_campaign(
src/ops/update_campaign_schedule.rs:206:         let campaign = match store.configurable_campaign(
src/ops/update_campaign_entry_limits.rs:197:         let campaign = match store.configurable_campaign(
src/ops/delete_campaign_entry_limits.rs:197:         let campaign = match store.configurable_campaign(
src/ops/update_campaign_flow_association.rs:200:        ... (4 more configuration writers: communication limits/time, update and delete)
src/ops/put_outbound_request_batch.rs:242:         let configured = match store.dialable_campaign(
src/ops/put_profile_outbound_request_batch.rs:202:         if let Err(rejected) = store.dialable_campaign(
src/ops/start_campaign.rs:193 / pause_campaign.rs:193 / resume_campaign.rs:198 / stop_campaign.rs:195:  act_on_campaign(
```

The store itself names the configuration half as nine operations — src/state.rs:3774-3778:

```
    /// The one place the configuration-change rule of this service lives, so the
    /// configuration writers whose own model declares `InvalidCampaignStateException` —
    /// `UpdateCampaignSource`, `UpdateCampaignSchedule`,
    /// `UpdateCampaignFlowAssociation`, the communication-limits, communication-time
    /// and entry-limits updates and their deletions — cannot disagree about it
```

and the dialling half as two — src/state.rs:3822-3823:

```
    /// The one place the dialability rule of this service lives, so
    /// `PutOutboundRequestBatch` and `PutProfileOutboundRequestBatch` cannot disagree
```

The omitted operations really are gated and really are judged on the CLOCK-derived state: `UpdateCampaignSchedule` resolves its campaign through `store.configurable_campaign(... now)` and answers `InvalidCampaignStateException { state: current.as_wire() ... }` (src/ops/update_campaign_schedule.rs:206-238), and `PutProfileOutboundRequestBatch` answers `ConflictException` on `DialRejected::NotDialable` (src/ops/put_profile_outbound_request_batch.rs:202-233).

Test coverage surveyed (why this is LOW, not HIGH): the refusals themselves are asserted outside this census — `tests/all/campaign_configuration_is_one_rule.rs:1199-1201` drives all nine configuration writers against a `Completed` campaign ("inside a run window that has since closed, so it is `Completed`"), and `tests/all/outbound_batch_is_one_rule.rs:205-207` drives both batch operations at `state: "Completed"`. What is missing is the census's own membership and its stated refusal, not the behaviour.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_schedule_completion.rs:562-568`: the case doc claims every state-gated operation refuses with HTTP 409 `InvalidCampaignStateException` naming `Completed`, and that "The rows are the gated operations themselves — the dialling path, the configuration path and every lifecycle action."
2. Read the same file at `:238-252` (`enum StateRefusal`) and `:263-290` (`assert_state_refusal`): the crate states TWO state refusals, and the `Conflict` arm asserts `ConflictException` with no `state` member — contradicting the sentence in step 1.
3. Count the rows at `:576-664` that the loop at `:666-673` drives: ten, five of which carry `refusal: StateRefusal::Conflict` (`PutOutboundRequestBatch`, `StartCampaign`, `PauseCampaign`, `ResumeCampaign`, `StopCampaign`).
4. Run `grep -n 'configurable_campaign(\|dialable_campaign(\|act_on_campaign(' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/*.rs` — fifteen handlers pass through a campaign state gate: nine configuration writers, two dial batches, four lifecycle actions.
5. Diff the two lists: `PutProfileOutboundRequestBatch`, `UpdateCampaignSchedule`, `UpdateCampaignSource`, `UpdateCampaignEntryLimits` and `DeleteCampaignEntryLimits` are gated but are not rows of the census.
6. Read `src/state.rs:3774-3778` and `:3822-3823`: the store's own enumerations name nine configuration writers and two dialling paths, confirming the five omitted operations belong to the class.
7. Read `src/ops/update_campaign_schedule.rs:206-238` and `src/ops/put_profile_outbound_request_batch.rs:202-233`: both resolve their campaign through the shared clock-judged gate and answer the gate's refusal, so each is a row the census would have.
