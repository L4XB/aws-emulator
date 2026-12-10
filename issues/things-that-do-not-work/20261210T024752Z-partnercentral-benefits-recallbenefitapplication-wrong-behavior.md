Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# A tag change to a recalled application leaves the recall's idempotency window open, although the crate states any change to the record closes it

_Filed: 2026-12-10T02:47:52Z_
_Operation: RecallBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RecallBenefitApplication` makes its recall idempotent by remembering the recall's `ClientToken` on the application (`BenefitApplication::recall_client_token`). The crate states the window's lifetime in three places: it "opens here and closes at the next change to the record" (recall handler), and `BenefitApplication::revise` — the one function every write path that changes the record goes through — clears the token because "the record the recall left has moved on, so replaying that recall must not answer as a retry of it".

`TagResource` and `UntagResource` change the stored benefit-application record (they write `resource.tags`, and the crate's own terminal gate rationale says "the tag set this merge would write is part of that record"), but neither clears `recall_client_token` and neither calls `revise`. So the recall window stays open across a tag change.

Observable effect: create -> submit -> recall(ClientToken T, Reason R) -> TagResource (record changed) -> recall(T, R) again is answered 200 as a replay that changes nothing. Substituting an `UpdateBenefitApplication` that changes the record for the TagResource call makes the identical replay answer 409 `ConflictException` — the behaviour the crate's own test states and pins. One logical situation ("the record the recall left has moved on") therefore gets two different answers depending on which write moved it.

The stated reason the tagging handlers give for not calling `revise` covers only `Revision` and `UpdatedAt` ("a tag set is resource metadata the model binds on no application output, so tagging leaves both as they were"); it says nothing about the recall token that `revise` also clears, so the recall window is dropped silently rather than deliberately.

## Evidence

The rule, stated by `BenefitApplication::revise` — `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1366-1372`:
```rust
    /// Any such change also ENDS a recall's idempotency window: the record the recall
    /// left has moved on, so replaying that recall must not answer as a retry of it. A
    /// recall itself records its token after calling this.
    pub fn revise(&mut self, now_millis: i64) {
        self.recall_client_token = None;
```

The same rule in the recall handler — `src/ops/recall_benefit_application.rs:329-332`:
```rust
        // Recorded AFTER the revision, which clears the previous recall's token: this
        // recall's idempotency window opens here and closes at the next change to the
        // record. The request's fingerprint goes with the token, so only THIS request
        // replays it.
```

The tagging handler asserting that the tag set is part of that record — `src/ops/tag_resource.rs:235-237`:
```rust
        // AWS has finished with a terminal resource, so its stored record admits no change —
        // and the tag set this merge would write is part of that record (see the module doc
        // above).
```

...and then changing it without closing the window — `src/ops/tag_resource.rs:265-269`:
```rust
        // `Revision` and `UpdatedAt` describe the application's own content, which the
        // update operations move; a tag set is resource metadata the model binds on no
        // application output, so tagging leaves both as they were and is observed
        // through `ListTagsForResource`.
        resource.tags = merged;
```

The same omission on the removal path — `src/ops/untag_resource.rs:232-239`:
```rust
        // `Revision` and `UpdatedAt` describe the application's own content, which the
        // update operations move; a tag set is resource metadata the model binds on no
        // application output, so untagging leaves both as they were — the same rule
        // `crate::ops::tag_resource` applies — and is observed through
        // `ListTagsForResource`.
        for key in &input.tag_keys {
            resource.tags.remove(key);
        }
```
Neither handler is gated on the application being non-draft: `terminal_change_refusal` refuses only `TERMINAL_STATUSES` (`state.rs:171`: `&[STATUS_APPROVED, STATUS_REJECTED, STATUS_CANCELED]`), so a just-recalled `PENDING_SUBMISSION` application is tagged normally.

Why the replay then still answers success — `state.rs:1340-1355` (`recall_retry`): it answers `Ok(true)` whenever `recall_client_token` is still set, the status is `STATUS_PENDING_SUBMISSION` and the fingerprint matches; `src/ops/recall_benefit_application.rs:255-265` returns `Ok(RecallBenefitApplicationOutput {})` on that `Ok(true)`, before the status gate at `:278-284` can refuse a draft.

Test coverage of the behaviour the tagging path diverges from — `tests/all/recall_benefit_application.rs:580-605`:
```rust
    // And a change to the record closes the window too: after an update, the token names
    // a recall that no longer describes the stored record, so the replay is a new request
    // against a draft application — which is not recallable.
...
    assert_eq!(
        status, 409,
        "case \"replay after an update\": expected 409 once the record moved on, got {status} {out:?}"
    );
```
and `tests/all/write_that_changes_nothing.rs:379-382`: "A write that changed nothing leaves the idempotency window a preceding `RecallBenefitApplication` opened OPEN — replaying that recall is still recognised as a retry — while a write that DID change the record closes it, because the record the recall left has moved on." Neither test exercises a tag change between the recall and its replay, and no test pins the recall window staying open across one, so closing it there leaves every existing assertion (including the `Revision`/`UpdatedAt` assertions in `tests/all/resource_tagging.rs` and `tests/all/tag_cap.rs`) unchanged.

## Steps to Reproduce

1. `CreateBenefitApplication` in catalog `AWS`, then `SubmitBenefitApplication` on the returned Id.
2. `RecallBenefitApplication` with `ClientToken: "tok-1"` and `Reason: "reworking"` — 200; the application is back in `PENDING_SUBMISSION` and `recall_client_token` holds `tok-1`.
3. `TagResource` with the application's ARN and a tag the resource does not carry — 200, and `ListTagsForResource` now reports it, so the stored record changed.
4. Repeat the step-2 `RecallBenefitApplication` request verbatim: it is answered 200 as a replay (`src/ops/recall_benefit_application.rs:262`), because nothing cleared `recall_client_token`.
5. Re-run the scenario replacing step 3 with an `UpdateBenefitApplication` that changes `Name`: the identical step-4 request is answered 409 `ConflictException` (`tests/all/recall_benefit_application.rs:596-605`). Two writes that both change the record give the replay two different answers.
