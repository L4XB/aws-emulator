Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 6cd73ba45e1787d22008f30bfbef5caeae9feb6c

# revise's census claims EVERY change to the stored record moves the Revision, which end_recall_window and the tagging handlers in the same crate contradict

_Filed: 2027-01-01T20:31:46Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6cd73ba45e1787d22008f30bfbef5caeae9feb6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BenefitApplication::revise` states the crate's optimistic-concurrency rule as a census over every write: "EVERY call that changes the stored record moves it" (the revision). Fifteen lines below, `BenefitApplication::end_recall_window` states the opposite for one whole class of write: a tag-set change "moves neither of those two" (the revision and `UpdatedAt`) "and so pays it here, on its own". The tag set IS part of the stored record — it is the `BenefitApplication::tags` field on the same struct — and `UntagResource` (with its sibling `TagResource`) is the handler that writes it: it removes keys from `resource.tags` and then calls `resource.end_recall_window()` without ever calling `revise`, so a successful removal changes the stored record and leaves the revision where it was.

So one rule has two mutually exclusive censuses in one file, and the exception is instantiated by real, tested code. The defect is the over-broad sentence under `revise`, not the tagging behaviour: a maintainer reading `revise`'s census and applying it literally would add a `revise(now)` to the tagging write paths — moving `Revision`/`UpdatedAt` on a tag write and breaking the behaviour `tests/all/resource_tags.rs` pins — while a maintainer reading `end_recall_window`'s census would conclude the revision rule admits exceptions for any member the model binds on no application output. Narrowing `revise`'s sentence to the class it actually covers (the application's own content and the caller-driven status transitions, which is exactly the list its own colon-clause enumerates) leaves every response byte-identical and every existing test unchanged.

## Evidence

The over-broad census, `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1398-1402` (doc of `revise`):
```
    /// The revision is the application's optimistic-concurrency token — the `Revision` a
    /// write has to carry to be accepted — so EVERY call that changes the stored record
    /// moves it: a change to the application's own content, and equally a status
    /// transition the caller drove, because a caller holding the revision it read before
    /// that change no longer holds the current one.
```

The contradicting census, fifteen lines below in the same file — `src/state.rs:1417-1423` (doc of `end_recall_window`):
```
    /// EVERY call that changes the stored record owes this, whichever PART of that record
    /// it changed. A change to the application's own content pays it through
    /// [`BenefitApplication::revise`], which moves the revision and `UpdatedAt` beside it;
    /// a change the model binds on no application output — the tag set the tagging
    /// operations write, read back through `ListTagsForResource` — moves neither of those
    /// two and so pays it here, on its own.
```

The tag set is a field of the stored record, `src/state.rs:1282`:
```
    pub tags: BTreeMap<String, String>,
```

The handler that instantiates the exception — `src/ops/untag_resource.rs:237-254`:
```rust
        // `Revision` and `UpdatedAt` describe the application's own content, which the
        // update operations move; a tag set is resource metadata the model binds on no
        // application output, so untagging leaves both as they were — the same rule
        // `crate::ops::tag_resource` applies — and is observed through
        // `ListTagsForResource`.
...
        let mut changed = false;
        for key in &input.tag_keys {
            changed |= resource.tags.remove(key).is_some();
        }
        if changed {
            resource.end_recall_window();
        }
```
and its sibling, `src/ops/tag_resource.rs:272-288`, which says the same and likewise calls only `resource.end_recall_window()`.

Test coverage pinning the behaviour the fix must preserve (so the fix is to the sentence, not to the handlers): `tests/all/resource_tags.rs:272-312`:
```
/// A tag set is resource metadata, so a removal moves neither `Revision` nor `UpdatedAt`
/// — the rule `TagResource` follows — while the tags themselves do change.
#[tokio::test]
async fn untag_leaves_the_application_revision_and_updated_at_alone() {
...
    for member in ["Revision", "UpdatedAt", "Status"] {
        assert_eq!(
            before[member], after[member],
```
and `tests/all/status_transition_revision.rs`, which pins that every status transition DOES move the revision.

## Steps to Reproduce

1. Read `src/state.rs:1398-1402`: `revise`'s doc states that EVERY call that changes the stored record moves the revision.
2. Read `src/state.rs:1417-1423`, fifteen lines below in the same file: `end_recall_window`'s doc states that a tag-set change — 'the tag set the tagging operations write' — 'moves neither of those two' (the revision and `UpdatedAt`).
3. Read `src/state.rs:1282` and confirm `tags` is a field of the stored `BenefitApplication` record, i.e. a tag write is a change to the stored record.
4. Read `src/ops/untag_resource.rs:248-254`: a successful removal mutates `resource.tags` and calls only `resource.end_recall_window()`; `revise` is never called, so the revision does not move.
5. Run `tests/all/resource_tags.rs::untag_leaves_the_application_revision_and_updated_at_alone`: it passes, pinning the exception `revise`'s census says cannot exist.
