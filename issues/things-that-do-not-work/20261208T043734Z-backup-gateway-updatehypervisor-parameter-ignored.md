Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Commit: 1877a4cdb98480fdefff86aba7408bf8f36aa6e4

# UpdateHypervisor discards Username and Password, although the operation doc says it updates them

_Filed: 2026-12-08T04:37:34Z_
_Operation: UpdateHypervisor | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `1877a4cdb98480fdefff86aba7408bf8f36aa6e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The modelled documentation for `UpdateHypervisor` states that the operation updates a hypervisor's host, username and password, and the two members have their own docs saying they are the updated credentials. The handler builds a `HypervisorUpdate` from only `Name`, `Host` and `LogGroupArn`; `input.username` and `input.password` are read nowhere and reach no store, so two of the five modelled input members are accepted and silently dropped.

The crate admits the gap in a comment rather than implementing it, and `ImportHypervisorConfiguration` drops the same two members for the same stated reason, so no hypervisor record in this service ever holds credentials. The consequence is that an update that carries new credentials is indistinguishable, through every operation of this service, from one that carries none: `TestHypervisorConfiguration` — the operation whose model doc is "Tests your hypervisor configuration to validate that backup gateway can connect with the hypervisor and its resources" and which itself takes `Username`/`Password` — resolves the hypervisor by `Host` alone and never consults the credentials it was handed, so a configuration test cannot reflect what an update wrote.

## Evidence

The model sentence that itself states the behaviour — `smithy_query(query="doc",shape="UpdateHypervisor")`:

```
<p>Updates a hypervisor metadata, including its host, username, and password. Specify which hypervisor to update using the Amazon Resource Name (ARN) of the hypervisor in your request.</p>
```

and `smithy_query(query="doc",shape="UpdateHypervisorInput",member="Username")`:

```
<p>The updated username for the hypervisor.</p>
```

`smithy_query(query="operation",operation="UpdateHypervisor")` shows both members on the input: `"Username": {"target": "Username", ... "sensitive": true}`, `"Password": {"target": "Password", ... "sensitive": true}`.

The handler drops them — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/update_hypervisor.rs:190-197:

```rust
        // `Username` and `Password` are `@sensitive` credentials no response member
        // carries, so they are not persisted — exactly as an import does not persist them:
        // a credential a store does not hold cannot leak out of one.
        let update = crate::state::HypervisorUpdate {
            name: input.name.clone(),
            host: input.host.clone(),
            log_group_arn: input.log_group_arn.clone(),
        };
```

The update struct has no field for them at all — src/state.rs:1819-1834:

```rust
/// Its `Username` / `Password` are `@sensitive` credentials no response member carries,
/// so — as in [`HypervisorConfiguration`] — they are deliberately absent here and never
/// persisted.
#[derive(Debug, Clone, Default)]
pub struct HypervisorUpdate {
    /// `Name`, or `None` to leave the stored name alone.
    pub name: Option<String>,
    /// `Host`, or `None` to leave the stored host alone.
    pub host: Option<String>,
    ...
}
```

and `update_hypervisor` writes only those three fields — src/state.rs:2465-2479 (`if let Some(name) … if let Some(host) … if let Some(log_group_arn) …`). The import drops them too, src/state.rs:1793-1797 and src/ops/import_hypervisor_configuration.rs:210-220, and `TestHypervisorConfiguration` resolves the hypervisor by host only, src/ops/test_hypervisor_configuration.rs:242-246:

```rust
        if !store
            .hypervisors_for_host(&input.host)
            .iter()
            .any(|record| crate::state::arn_is_in_region(&record.arn, &region))
```

Test coverage: `tests/all/hypervisor_update.rs` asserts which members an update writes (name, host, log group) and never asserts anything about the credentials; `tests/all/negative_paths.rs:55-60` only pins that a *constraint violation* on `Password`/`Username` does not echo the value. Nothing pins the drop.

## Steps to Reproduce

1. Import a hypervisor with `ImportHypervisorConfiguration` (`Name`, `Host`, `Username`, `Password`).
2. Call `UpdateHypervisor` with that `HypervisorArn` and a new `Username` and `Password`: observe HTTP 200 with the record's ARN.
3. Call `GetHypervisor` and `ListHypervisors`, and inspect the stored `StoredHypervisor` through `crate::state::service_state(...).lock().hypervisor(arn)`: the record has no field for either credential, so nothing the request carried was retained.
4. Call `TestHypervisorConfiguration` for the same `Host` with arbitrary `Username`/`Password` (neither the imported nor the updated pair): observe HTTP 200, because the handler resolves only the host and never reads the credentials — so no call of this service can observe what step 2 sent.
