Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 5a8695d49a6bb70997c5dac679a6073be7c0fb8b

# ImportHypervisorConfiguration's own `## Errors` census documents only the two errors its handler never answers and omits the ValidationException it answers twice

_Filed: 2026-12-10T04:51:09Z_
_Operation: ImportHypervisorConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `5a8695d49a6bb70997c5dac679a6073be7c0fb8b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler in this crate whose module doc carries a `## Errors` section documents, beside the model's own error list, the service-common `ValidationException` that handler really answers and what it answers it for. `src/ops/import_hypervisor_configuration.rs` is one of only two files that does not: its `## Errors` section lists exactly `AccessDeniedException` (403) and `ConflictException` (409) — neither of which the handler can ever construct — and says nothing about `ValidationException`, even though the handler answers it on BOTH of its refusal paths (the prose tag rules, and the emulator's store ceiling) and the operation's error enum widens itself with that very shape through `extra_errors`.

So the one error class a client of this operation can actually receive from a refusal is the one the file's error census does not mention, while the two it does mention are dead variants. A maintainer reading that section to learn how the import refuses a bad `Tags` pair is told nothing, and a maintainer reading it to learn when the import answers 403/409 is pointed at branches that do not exist. The sibling files state both facts explicitly in the same place.

The same omission exists in `src/ops/test_hypervisor_configuration.rs:95-100` (whose handler answers `ValidationException` for its `InvalidParameter` refusal and through `resolve_resource_arn`), but that file at least restates the fact on the error enum; the import file does not restate it anywhere.

## Evidence

The census that names only the two dead variants — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/import_hypervisor_configuration.rs:68-73`:
```
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The operation cannot proceed because you have
//!   insufficient permissions.
//! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
//!   supported.
```

The operation really does carry `ValidationException`, declared on the enum — `src/ops/import_hypervisor_configuration.rs:89-99`:
```
#[smithy_macros::operation_error(
    "com.amazonaws.backupgateway#ImportHypervisorConfiguration",
    extra_errors = ["ValidationException", "InternalServerException"]
)]
#[derive(Debug)]
pub enum ImportHypervisorConfigurationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    ValidationException(ValidationException),
    InternalServerException(InternalServerException),
}
```
(and the model lists it: `smithy_query(query="operation",operation="ImportHypervisorConfiguration")` -> errors include `{"shape": "ValidationException", "errorKind": "client", "httpError": 400}`.)

The handler answers it twice, and answers neither of the two the census names — `src/ops/import_hypervisor_configuration.rs:167-176`:
```
        let tags = crate::state::tag_map(input.tags.as_deref().unwrap_or(&[])).map_err(
            |message| {
                ImportHypervisorConfigurationErrorModeled::ValidationException(
                    ValidationException {
                        error_code: None,
                        message: Some(message),
                    },
                )
            },
        )?;
```
and `:192-202`:
```
            return Err(ImportHypervisorConfigurationErrorModeled::ValidationException(
                ValidationException {
                    error_code: None,
                    message: Some(format!(
                        "This emulator stores at most {} hypervisors and already holds \
                         that many; delete one before importing another.",
```
`grep -n 'AccessDeniedException\|ConflictException' src/ops/import_hypervisor_configuration.rs` finds them only in the doc (`:70`, `:72`) and the enum (`:95`, `:96`) — no handler path constructs either.

The convention the sibling handlers keep — `src/ops/delete_hypervisor.rs:67-70`:
```
//! * `ValidationException` (HTTP 400) — the service-common validation refusal, answered for
//!   a `HypervisorArn` that identifies no hypervisor of this endpoint at all: one whose
//!   region segment is not this endpoint's, or whose resource type is not a hypervisor.
//!   `ErrorCode` [`crate::state::INVALID_RESOURCE_ARN`].
```
and `src/ops/put_bandwidth_rate_limit_schedule.rs:90-102`:
```
//! * `ValidationException` (HTTP 400) — the refusal for a schedule whose intervals cannot
//!   hold together on one appliance, `ErrorCode`
//!   [`crate::state::BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID`] ...
```
The same bullet exists in `get_gateway.rs:64`, `delete_gateway.rs:63`, `get_hypervisor.rs:65`, `update_hypervisor.rs:80`, `update_gateway_information.rs:68`, `update_gateway_software_now.rs:69`, `get_bandwidth_rate_limit_schedule.rs:78`, `get_hypervisor_property_mappings.rs:73`, `get_virtual_machine.rs:68`, `disassociate_gateway_from_server.rs:72`, `associate_gateway_to_server.rs:76`, `tag_resource.rs:76`, `untag_resource.rs:77`, `list_tags_for_resource.rs:68`, `put_maintenance_start_time.rs:91`, `put_hypervisor_property_mappings.rs:102` and `start_virtual_machines_metadata_sync.rs:97` — 19 of the 21 handler docs that have an `## Errors` section; `import_hypervisor_configuration.rs` and `test_hypervisor_configuration.rs` are the two that omit it.

Test coverage of the behaviour the doc fails to describe: `tests/all/tag_value_spaces.rs:11-13` drives the `ValidationException` of `ImportHypervisorConfiguration` ("on EVERY operation of this service that accepts `Tags` — `TagResource`, `CreateGateway` and `ImportHypervisorConfiguration`"), and `tests/all/aws_tag_rules_span_every_tag_pair.rs` and `tests/all/refusal_names_the_member_one_way.rs:51-56` (`TAG_PAIR_OPERATIONS` includes `"ImportHypervisorConfiguration"`) pin it too.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/import_hypervisor_configuration.rs:68-73` and read the `## Errors` section: it documents `AccessDeniedException` and `ConflictException` only.
2. Run `grep -n 'AccessDeniedException\|ConflictException' src/ops/import_hypervisor_configuration.rs`: the only hits are the two doc bullets (`:70`, `:72`) and the two enum variants (`:95`, `:96`) — no `handle` path constructs either, so neither error is reachable.
3. Run `grep -n 'ValidationException' src/ops/import_hypervisor_configuration.rs`: it is declared in `extra_errors` (`:91`) and on the enum (`:97`), and constructed twice in `handle` (`:169` for the tag rules, `:192` for the store ceiling) — yet it appears nowhere in the `## Errors` section.
4. Compare with any sibling that has an `## Errors` section, e.g. `src/ops/delete_hypervisor.rs:67-70` or `src/ops/put_bandwidth_rate_limit_schedule.rs:90-102`: each documents the `ValidationException` its handler answers and what for.
5. Conclude the import file's error census is the stale half: it should carry the `ValidationException` bullet naming the two conditions its handler refuses with (a tag pair this service may not persist, and the emulator's hypervisor-store ceiling), and state that the two modelled errors it lists are not reachable — exactly as `put_maintenance_start_time.rs:78-80` already does for its own unreachable `ConflictException`.
