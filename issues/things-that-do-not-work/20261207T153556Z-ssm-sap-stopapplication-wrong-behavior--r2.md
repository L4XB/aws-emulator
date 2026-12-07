Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 23dc2beacf401bd1a002d5649082bf3a91e773fc

# StopApplication's post-EC2-hop write takes the store guard without settling and mints the Region partition

_Filed: 2026-12-07T15:35:56Z_
_Operation: StopApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `23dc2beacf401bd1a002d5649082bf3a91e773fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StopApplication` is the only handler in this crate that takes the store guard TWICE: once in `record_stop` (before the awaited EC2 hop) and once in `record_instance_milestones` (after it). The second critical section breaks two invariants the crate states for itself everywhere else:

1. It does NOT call `state.settle(..)` before writing, although the crate states that every path that takes the guard materialises what the clock already owes first — and `record_stop`, in the very same file, does exactly that one line after taking the guard.
2. It reaches the partition with the MINTING accessor `state.region_entry(region)` unconditionally, although every other write path in this crate resolves the resource through the non-minting `state.region(..)` first and only then reaches for `region_entry`, with an explicit comment saying why.

In addition, the handler's own comment above `record_stop` claims that "Everything this service's own store has to do is done here" — which the later call to `record_instance_milestones`, a second store write, contradicts.

Today no response differs (the operation records that keep a partition non-empty are never removed except by the retention ceiling, and a target milestone's status is computed at read time), so this is an invariant violation rather than a wrong body — but it is the one store write in the crate that is not brought up to date before it runs, and it is the one that can mint a partition for a Region whose records have gone.

## Evidence

Rule the crate states for itself — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2072-2073:
```
    /// Every handler calls this first, so each one reports the same thing about a
    /// resource at the same instant.
```

The sibling path in the SAME file does it — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:259-260:
```
    let mut state = state.lock();
    state.settle(now);
```

The post-hop path does not — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:226-227:
```
    let mut state = state.lock();
    let region_state = state.region_entry(region);
```
(no `settle`, and `region_entry` rather than `region`).

The non-minting convention every other write path states — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/delete_resource_permission.rs:189-190:
```
        // `ValidationException` this operation declares. Reading the Region first mints
        // no partition for one that holds nothing (`region`, not `region_entry`).
```
and services/service-com-amazonaws-ssmsap-ssmsap/src/ops/tag_resource.rs:172-176:
```
        // Every handler materialises what the clock already owes first, so this call
        // acts on the same resources as any other call at this instant — a settling
        // change that stopped deriving a resource has already taken that resource's tags
        // by the time this write resolves the ARN.
        state.settle(::std::time::SystemTime::now());
```

The comment the second write contradicts — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:182-185:
```
        // Everything this service's own store has to do is done here, with the guard held
        // for exactly that long: the EC2 hop below is awaited, and this lock is never held
        // across a call to another service.
        let (operation_id, instances_to_shut_down) = record_stop(&state, input, &region, now)?;
```
followed at line 198 by a second store write:
```
        record_instance_milestones(&state, &region, &operation_id, &asked, now);
```

Test coverage: `tests/all/ec2_instance_shutdown.rs` drives this path (`StopApplication` with `IncludeEc2InstanceShutdown`) and `tests/all/operation_event_resources.rs` reads the milestones back, but neither exercises a second guard acquisition that has fallen behind the clock, so nothing pins the current behaviour of this critical section.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs and compare the two functions that take the store guard: `record_stop` (line 259-260, `state.lock()` then `state.settle(now)`) and `record_instance_milestones` (line 226-227, `state.lock()` then `state.region_entry(region)` with no `settle`).
2. Read src/state.rs:2072-2073, which states the invariant that every path that takes the guard settles first.
3. Read src/ops/tag_resource.rs:172-176, src/ops/untag_resource.rs:176-180 and src/ops/delete_resource_permission.rs:173-178: each write path settles immediately after taking the guard and resolves through the non-minting `state.region(..)` before reaching `region_entry`.
4. Read src/ops/stop_application.rs:182-185 ('Everything this service's own store has to do is done here') against line 198, where a second store write is made after the EC2 hop.
