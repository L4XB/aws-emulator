Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 94cf1e890dac329945d8b22dacccba0af04b1301

# TestHypervisorConfiguration's missing-hypervisor census names three of the nine operations the crate's own census test classifies as the subject

_Filed: 2026-12-28T13:32:36Z_
_Operation: TestHypervisorConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `94cf1e890dac329945d8b22dacccba0af04b1301`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`test_hypervisor_configuration.rs` tells a reader that its `HypervisorNotFound` refusal is "the same answer ... every other operation of this service that resolves a hypervisor AS THE SUBJECT of the call gives" and then enumerates exactly three — `get_hypervisor`, `delete_hypervisor`, `update_hypervisor` — adding that this enumeration "is the scope `crate::state::HYPERVISOR_NOT_FOUND` itself states".

That is wrong on both halves. Three further handlers of this same crate reach `crate::state::MissingResource::Hypervisor` for an ARN the store holds no hypervisor under (`PutHypervisorPropertyMappings`, `GetHypervisorPropertyMappings`, `AssociateGatewayToServer`), and the three tagging operations reach the identical arm through `MintedResource::missing()`. Worse, the very constant the sentence defers to — `HYPERVISOR_NOT_FOUND` — names `AssociateGatewayToServer` EXPLICITLY as being inside its scope, so the handler doc contradicts the home it claims to restate. The crate's own census test classifies nine operations as `Resolves::Subject`, six of them absent from this parenthetical.

The defect is the stale list itself: this doc is the place a maintainer is pointed at to learn which operations answer the condition, so the next handler that resolves a hypervisor has no correct census to check itself against, and a reader auditing `TestHypervisorConfiguration` against `HYPERVISOR_NOT_FOUND` is told the two agree when they do not. Nothing on the wire changes; the enumeration must be brought back in line with the arm's real callers (or stop enumerating and defer to `HYPERVISOR_NOT_FOUND` alone).

## Evidence

The claim, in the handler's own module doc — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/test_hypervisor_configuration.rs:117-121:
```
//!   this is the same answer — status, `ErrorCode` and sentence alike — every other
//!   operation of this service that resolves a hypervisor AS THE SUBJECT of the call gives
//!   (`get_hypervisor`, `delete_hypervisor`, `update_hypervisor`), which is the scope
//!   [`crate::state::HYPERVISOR_NOT_FOUND`] itself states and not every member carrying a
//!   hypervisor ARN
```

The scope that constant REALLY states, naming a fourth operation outright — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:328-336:
```
/// found" ... — for every
/// operation of this service that resolves a hypervisor IN ORDER TO read, write or act on
/// the record it names, including one whose own `errors`
/// list declares that shape nowhere: `AssociateGatewayToServer` models only `ConflictException`
/// beside this service's common errors
/// ... and carries
/// this condition in that shape all the same, widening its error enum to reach it
```

The three omitted handlers that construct the very same arm:
- services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/put_hypervisor_property_mappings.rs:200-203:
```
fn hypervisor_not_found() -> PutHypervisorPropertyMappingsError {
    crate::state::MissingResource::Hypervisor
        .refusal(PutHypervisorPropertyMappingsErrorModeled::ResourceNotFoundException)
}
```
- services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/get_hypervisor_property_mappings.rs:203-204:
```
        let missing = match stored {
            None => Some(crate::state::MissingResource::Hypervisor),
```
- services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/associate_gateway_to_server.rs:267-269:
```
                crate::state::AssociationRefusal::NoSuchServer => {
                    missing_resource(crate::state::MissingResource::Hypervisor)
                }
```

Test coverage proving the real census is nine, not three — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/a_resolved_hypervisor_is_not_always_the_subject.rs:121-174 marks `GetHypervisor`, `UpdateHypervisor`, `DeleteHypervisor`, `GetHypervisorPropertyMappings`, `PutHypervisorPropertyMappings`, `AssociateGatewayToServer`, `TagResource`, `ListTagsForResource` and `UntagResource` as `Resolves::Subject`, whose doc at line 92-94 reads:
```
    /// The record is the SUBJECT of the call, so an ARN naming none is the missing
    /// hypervisor.
    Subject,
```
and services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/missing_hypervisor_is_named_two_ways.rs:132-186 drives the same nine routes to the `HypervisorNotFound` answer. Both suites pass today — the code is right and only the handler's census sentence is stale.

## Steps to Reproduce

1. Read services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/test_hypervisor_configuration.rs:117-121 and note the enumeration "(`get_hypervisor`, `delete_hypervisor`, `update_hypervisor`)" presented as "every other operation of this service that resolves a hypervisor AS THE SUBJECT of the call".
2. grep the crate for the arm that enumeration is about: `grep -rn "MissingResource::Hypervisor" services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops` — it returns put_hypervisor_property_mappings.rs, get_hypervisor_property_mappings.rs, associate_gateway_to_server.rs, update_hypervisor.rs, get_hypervisor.rs and delete_hypervisor.rs, three of which the sentence omits.
3. Read services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:328-336, the scope the sentence says it is restating, and see `AssociateGatewayToServer` named inside it by name.
4. Read services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/a_resolved_hypervisor_is_not_always_the_subject.rs:121-174 and count nine `Resolves::Subject` rows against the parenthetical's three.
