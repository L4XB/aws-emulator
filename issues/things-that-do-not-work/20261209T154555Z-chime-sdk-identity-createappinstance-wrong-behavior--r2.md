Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# CreateAppInstance's tag rollback holds the shared tag-directory guard while locking the shared app-instance directory, breaking the lock-order invariant both directories document

_Filed: 2026-12-09T15:45:55Z_
_Operation: CreateAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` documents the SAME invariant on every shared Chime directory this crate touches: a writer takes `service_state` first and that directory second, and nobody holds one shared directory while taking another store — which is what the doc says makes the order un-invertible.

`CreateAppInstance`'s tag rollback breaks the second half of that invariant. The tag-directory guard is produced as a temporary inside the scrutinee of an `if let`, and this workspace is edition 2021 (`Cargo.toml:477`), where a temporary created in the `if let` scrutinee lives until the END of the whole `if let` statement — i.e. across its body. The body then takes a second shared store, `published_app_instances`, so `instance_directory.lock()` is called while the `chime_tags` guard is still held. Nothing in the source makes that nesting visible: there is no binding for the guard and no comment about holding it, so the hold is an accident of where `.lock()` was written rather than a stated decision.

The crate's own sibling delete path shows what the invariant looks like when it is honoured: `DeleteAppInstance` BINDS the tag guard, explicitly `drop(tags)`s it, and only then reaches for the identity-name, admin and app-instance directories — so the delete never holds two shared directories at once, while the create does. The result is that this one code path, and only this one, establishes an undocumented order between `chime_tags` and `published_app_instances` (tags first). Any future writer that takes those two the other way round — exactly what the directories' own doc says cannot happen — deadlocks the emulator, and the hold is invisible at the call site that would have to be audited for it. There is no behavioural difference today (no current path in this crate or in the sibling messaging crate holds `published_app_instances` while taking `chime_tags`), which is why this is filed LOW: the defect is the broken stated invariant and the latent inversion it leaves behind, not a wrong response.

## Evidence

The invariant, stated on the tag directory — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:820-821:
```
/// LOCK ORDER: a writer takes [`service_state`] first and this directory second, and no
/// reader holds this one while taking another store, so the order cannot invert.
```
and stated identically on the app-instance directory — src/state.rs:877-878:
```
/// LOCK ORDER: a writer takes [`service_state`] first and this directory second, and no
/// reader holds this one while taking another store, so the order cannot invert.
```

The code that holds the first while taking the second — src/ops/create_app_instance.rs:288-299:
```
        if !tags.is_empty() {
            if let ::service_common::chime_tags::Tagged::TooManyTags(requested) =
                tag_directory.lock().tag(&arn, tags)
            {
                // Nothing else has been written for this instance yet — the token below is
                // recorded only once the create stands — so this is the whole of it. The
                // removal is the raw one: an instance this create never handed out was
                // never deleted, so nothing is withdrawn for its ARN.
                let _refused = state.app_instances.remove(&arn);
                // And out of the shared directory with it — WITHOUT a withdrawal, because
                // an instance this create never handed out was never deleted either.
                let _unpublished = instance_directory.lock().forget(&arn);
```
The guard returned by `tag_directory.lock()` on line 290 is an unbound temporary in the `if let` scrutinee, so under this workspace's edition (Cargo.toml:477 `edition = "2021"`) it is still alive on line 299 when the second shared store is locked.

The sibling path in the same crate that keeps the two from nesting — src/ops/delete_app_instance.rs:244, 268 and 294:
```
        let mut tags = tag_directory.lock();
...
        drop(tags);
...
        let _withdrawn = instance_directory.lock().withdraw(&input.app_instance_arn);
```
(The two other create handlers also bind the guard rather than nesting under it: src/ops/create_app_instance_user.rs:345 `let mut tag_directory = tag_directory.lock();` … :370 `drop(tag_directory);`, and src/ops/create_app_instance_bot.rs:328/347.)

Test coverage: tests/all/resource_tagging.rs pins the create-time `Tags` rule and tests/all/app_instance_lifecycle.rs the create/delete round trip; neither exercises the refused-merge rollback branch of `create_app_instance.rs:288-299`, so nothing pins the nesting either way, and the fix (binding the guard and dropping it before the rollback, as the delete and the two sibling creates do) changes no response and no existing test.

## Steps to Reproduce

1. Read src/state.rs:820-821 and src/state.rs:877-878: both shared directories document that no caller holds one of them while taking another store, 'so the order cannot invert'.
2. Read src/ops/create_app_instance.rs:288-299: the `chime_tags` guard is an unbound temporary in the `if let` scrutinee (line 290) and `instance_directory.lock()` is called inside that `if let`'s body (line 299).
3. Confirm the workspace edition in Cargo.toml:477 (`edition = "2021"`), under which a temporary created in an `if let` scrutinee is dropped only at the end of the whole `if let` statement — so the tag guard is held across line 299.
4. Contrast src/ops/delete_app_instance.rs:244/268/294, where the same tag guard is bound and explicitly dropped before the app-instance directory is locked, so that path holds only one shared directory at a time — the invariant the create path breaks.
5. Exercise the rollback branch to see both guards held: create an AppInstance, use the family's shared `POST /tags?operation=tag-resource` route to put 50 tags on the minted AppInstanceArn, then issue a `CreateAppInstance` whose `Tags` would exceed the per-resource maximum for an ARN the directory already holds tags for; the refused merge enters the body at lines 296-299 with the tag guard still held.
