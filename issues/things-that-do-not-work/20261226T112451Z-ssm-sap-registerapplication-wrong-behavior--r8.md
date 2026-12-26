Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: cdba6db6ff02efde3fdbe1345343f6d8cbdfd154

# state/ec2.rs calls the instance shutdown "the one hop that exists today" while discovery is a second hop through the same client

_Filed: 2026-12-26T11:24:51Z_
_Operation: RegisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cdba6db6ff02efde3fdbe1345343f6d8cbdfd154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/ec2.rs` holds the single EC2 client every hop out of this crate goes through. Its module header justifies living in its own module by stating that `super::ec2_shutdown` is "the one hop that exists today", so that "a second hop added later reaches EC2 the same way rather than building its own client".

That second hop already exists in this crate: `src/state/discovery.rs` runs `DescribeInstances` through exactly that client on every `RegisterApplication` and `StartApplicationRefresh`, and its own module header declares itself a hop into EC2 "over the one client every hop into EC2 goes through ([`super::ec2::client`])". So the crate holds two callers of `ec2::client`, and the census in `ec2.rs` names only one of them.

The discovery hop is not a minor one: its answer is what decides whether a registration settles `ACTIVATED`/`SUCCESS` or `FAILED`/`REGISTRATION_FAILED`, and the refusal it words is what `Application$StatusMessage` and the registration's operation record report. A maintainer reading `ec2.rs` to learn what this crate already asks EC2 is told the shutdown is the only such question.

## Evidence

The claim, `services/service-com-amazonaws-ssmsap-ssmsap/src/state/ec2.rs:12-14`:
```rust
//! The client lives here rather than beside the one hop that exists today
//! ([`super::ec2_shutdown`], which shuts the instances of a stopped application down), so
//! a second hop added later reaches EC2 the same way rather than building its own client.
```
The second hop it does not name, `src/state/discovery.rs:12-14`:
```rust
//! An instance is EC2's resource, not this service's, so whether a document can be run on
//! one is EC2's to answer: this asks it, over the one client every hop into EC2 goes
//! through ([`super::ec2::client`]), and reports a discovery as carried out only for an
```
and the call itself, `src/state/discovery.rs:114-121`:
```rust
    let client = super::ec2::client(ctx, region);
    let mut verdicts = Vec::with_capacity(instance_ids.len());
    for instance_id in instance_ids {
        let answer = client
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await;
```
The handlers that drive it — `src/ops/register_application.rs:198-200`:
```rust
        let discovery_refusal = crate::state::discovery::run_document(ctx, &region, &input.instances)
            .await
            .refusal();
```
and `src/ops/start_application_refresh.rs:173-175`:
```rust
        let discovery_refusal = crate::state::discovery::run_document(ctx, &region, &instances)
            .await
            .refusal();
```
The only other caller, `src/state/ec2_shutdown.rs:53`: `let client = super::ec2::client(ctx, region);`.

Test coverage: `tests/all/discovery_hop_answers.rs` and `tests/all/refresh_discovery.rs` exercise the discovery hop; `tests/all/ec2_instance_shutdown.rs` exercises the shutdown hop — so both hops are live and tested while the header names one.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state/ec2.rs:12-14, which names super::ec2_shutdown as "the one hop that exists today"
2. grep -n 'ec2::client' services/service-com-amazonaws-ssmsap-ssmsap/src — two callers come back: src/state/discovery.rs:114 and src/state/ec2_shutdown.rs:53
3. Read src/state/discovery.rs:12-14, which calls itself a hop into EC2 "over the one client every hop into EC2 goes through ([`super::ec2::client`])"
4. Confirm the hop is reached on a live path: src/ops/register_application.rs:198 and src/ops/start_application_refresh.rs:173 both await discovery::run_document
