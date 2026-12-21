Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 64bc6513a0cbd12622d9dd6c55c1198d1af097c5

# The campaign-id not-found census claims to span every operation that resolves a campaign by {id} but omits PutProfileOutboundRequestBatch

_Filed: 2026-12-18T06:14:19Z_
_Operation: PutProfileOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `64bc6513a0cbd12622d9dd6c55c1198d1af097c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/campaign_not_found_message.rs` is this crate's one home for the rule "a well-formed CampaignId that names no stored campaign is answered 404 with the sentence THAT operation's wire states". Its module header and the doc comment over its row table each make an unqualified COMPLETENESS claim: the table spans "every operation that resolves a campaign by `{id}`" / "Every operation that resolves a campaign by its `{id}` label".

The table is not that. `rows()` carries 20 rows. The model binds 21 operations to a `/v2/campaigns/{id}` route, and the one the table omits is `PutProfileOutboundRequestBatch` (`PUT /v2/campaigns/{id}/profile-outbound-requests`) — the only campaign-`{id}` operation whose name appears nowhere in the file (`grep -n 'profile' tests/all/campaign_not_found_message.rs` matches only the unrelated `arn:aws:profile:...` segment of the `UpdateCampaignSource` body at :158-159 and the control-campaign body at :286-287). Its sibling `PutOutboundRequestBatch` IS a row (:130-146), which is what makes the omission an asymmetry rather than a deliberate exclusion: the two batch operations resolve the campaign through the same store entry point and answer the same sentence.

Both test functions in the file — `every_campaign_id_lookup_answers_the_sentence_its_own_wire_states` (:302) and `a_deleted_campaign_answers_the_same_sentences` (:390) — iterate `rows()`, so the omitted operation is absent from the id-form cross-product (5 `CampaignId` forms) and from the deleted-campaign case too.

There is no wire-visible divergence today: the handler resolves the id through `dialable_campaign` and answers `DialRejected::NotFound` with `rejected.message()` (= `campaign_absent_message(id)`), exactly as its covered sibling does, and `tests/all/outbound_batch_is_one_rule.rs` does assert that one sentence for both batch operations. That is why this is LOW: the defect is the false completeness claim in the crate's one census for this rule — the file that exists so that no campaign-`{id}` operation's not-found sentence can go unassigned. The fix is to add the `PutProfileOutboundRequestBatch` row (method `PUT`, suffix `/profile-outbound-requests`, a one-element `profileOutboundRequests` body, `Sentence::Absent`); no handler, response or existing assertion changes.

## Evidence

The completeness claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_not_found_message.rs:20-24:

```
//! Asserted over a TABLE spanning every operation that resolves a campaign by `{id}`,
//! crossed with ids spanning `CampaignId` (len 1..256, pattern `^[-:/a-zA-Z0-9]+$`,
//! `smithy_query(query="shape", shape="CampaignId")`). A positive control creates a
//! campaign first, so the 404s below are the lookup failing and not the operations being
//! broken.
```

restated over the table itself — campaign_not_found_message.rs:75-77:

```
/// Every operation that resolves a campaign by its `{id}` label, with the sentence its
/// recorded wire states. The routes and required members are the model's
/// (`OPERATIONS.md`, generated from the Smithy model).
fn rows() -> Vec<Row> {
```

and the table under it holds 20 rows only — campaign_not_found_message.rs:78-245, whose operations are, in order: `DescribeCampaign`, `GetCampaignState`, `StartCampaign`, `PauseCampaign`, `ResumeCampaign`, `StopCampaign`, `DeleteCampaign`, `PutOutboundRequestBatch`, `UpdateCampaignName`, `UpdateCampaignSource`, `UpdateCampaignEntryLimits`, `UpdateCampaignCommunicationLimits`, `UpdateCampaignFlowAssociation`, `DeleteCampaignCommunicationLimits`, `DeleteCampaignEntryLimits`, `UpdateCampaignSchedule`, `UpdateCampaignCommunicationTime`, `UpdateCampaignChannelSubtypeConfig`, `DeleteCampaignChannelSubtypeConfig`, `DeleteCampaignCommunicationTime`.

The dial batch IS a row — campaign_not_found_message.rs:129-146:

```
        Row {
            operation: "PutOutboundRequestBatch",
            method: "PUT",
            suffix: "/outbound-requests",
```

The operation the model binds to that same `{id}` label and the table omits — OPERATIONS.md:196-198:

```
## PutProfileOutboundRequestBatch

- **Route:** `PUT /v2/campaigns/{id}/profile-outbound-requests`
```

It really does resolve a campaign by `{id}` and answer that plane's sentence — src/ops/put_profile_outbound_request_batch.rs:201-217:

```
        if let Err(rejected) = store.dialable_campaign(
            crate::state::CampaignRef {
                region: &region,
                id: &input.id,
            },
            now,
        ) {
            return Err(match &rejected {
                crate::state::DialRejected::NotFound { .. } => {
                    PutProfileOutboundRequestBatchErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: rejected.message(),
```

where that sentence is the ACTS-on-a-campaign one the census's second bullet assigns — src/state.rs:3415-3419:

```
    pub fn message(&self) -> String {
        match self {
            Self::NotFound { id } => campaign_absent_message(id),
```

Both of the file's cases iterate the same table, so the omission reaches both — campaign_not_found_message.rs:321 and :409:

```
    for row in rows() {
        for (id_case, id) in unknown_ids() {
```

```
    for row in rows() {
        let case = format!("{} after the delete", row.operation);
```

Test coverage surveyed (why this is LOW and not HIGH): the sentence itself IS asserted for this operation elsewhere — tests/all/outbound_batch_is_one_rule.rs:16-18 and :94-118:

```
//! * an id the request's region holds no campaign under is HTTP 404
//!   `ResourceNotFoundException` from either operation, with the one sentence the plane
//!   that ACTS on a campaign states about an absent one, naming the campaign asked for.
```

```
const BATCH_OPERATIONS: &[Batch] = &[
    Batch {
        operation: "PutOutboundRequestBatch",
        ...
        not_found_message: batch_not_found_message,
    Batch {
        operation: "PutProfileOutboundRequestBatch",
        suffix: "/profile-outbound-requests",
        ...
        not_found_message: batch_not_found_message,
```

```
fn batch_not_found_message(id: &str) -> String {
    campaign_absent_message(id)
}
```

so what is missing is the census row, not the behaviour — and `grep -n 'profile' tests/all/campaign_not_found_message.rs` confirms the operation appears nowhere in the census file (only `arn:aws:profile:...` at :158-159 and :286-287).

## Steps to Reproduce

1. Read `tests/all/campaign_not_found_message.rs:20` and `:75-77`: both state the table spans EVERY operation that resolves a campaign by its `{id}` label.
2. Read the table at `tests/all/campaign_not_found_message.rs:78-245` and count the rows: 20 operations, listed in the evidence above.
3. Compare against the model: `OPERATIONS.md` (or `smithy_query(query="digest")`) binds 21 operations to a `/v2/campaigns/{id}` route — the 20 above plus `PutProfileOutboundRequestBatch` (`PUT /v2/campaigns/{id}/profile-outbound-requests`, OPERATIONS.md:198).
4. Run `grep -n 'profile-outbound-requests\|PutProfileOutboundRequestBatch' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_not_found_message.rs` — no match, confirming the operation is driven nowhere in the census file, while its sibling `PutOutboundRequestBatch` is a row at `:130`.
5. Read `src/ops/put_profile_outbound_request_batch.rs:201-217`: the handler resolves `input.id` through `dialable_campaign` and answers `DialRejected::NotFound` with `rejected.message()`, i.e. `campaign_absent_message(id)` (`src/state.rs:3415-3419`) — the `Sentence::Absent` row the census would have given it.
6. Read `tests/all/outbound_batch_is_one_rule.rs:94-118`: that suite does assert the sentence for both batch operations, so the gap is the census's false completeness claim rather than an unasserted or mis-served refusal.
