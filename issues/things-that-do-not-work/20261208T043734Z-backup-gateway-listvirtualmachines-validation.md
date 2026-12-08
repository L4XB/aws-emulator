Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 1877a4cdb98480fdefff86aba7408bf8f36aa6e4

# ListVirtualMachines' HypervisorArn skips the one resource-identifier gate every other handler that carries one of this service's ARNs calls

_Filed: 2026-12-08T04:37:34Z_
_Operation: ListVirtualMachines | Class: validation_

> _Note: this issue was identified against the code base at commit `1877a4cdb98480fdefff86aba7408bf8f36aa6e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states the region/resource-type scope rule for *every* operation that carries one of this service's resource ARNs, names the single helper that answers it (`resolve_resource_arn`) and names the refusal it answers with (`ValidationException` + `InvalidResourceARN`). Nineteen handlers in this crate call that helper on their ARN members — `GetHypervisor`, `UpdateHypervisor`, `DeleteHypervisor`, `GetHypervisorPropertyMappings`, `PutHypervisorPropertyMappings`, `StartVirtualMachinesMetadataSync` and `AssociateGatewayToServer`'s `ServerArn` all gate the very same `ServerArn`-targeted member.

`ListVirtualMachines` carries a `HypervisorArn` that targets that same `ServerArn` shape and never calls the helper. The only thing done with the string is a `==` comparison against `machine.hypervisor_arn` inside the page predicate. So a `HypervisorArn` whose region segment is not this endpoint's, and one whose resource type is `gateway/…` or `vm/…` rather than `hypervisor/…`, are both answered `200` with an empty `VirtualMachines` list and no `NextToken` — a response a client cannot tell from "that hypervisor's inventory is empty" — where the identical string handed to any sibling hypervisor operation is refused with `ValidationException` / `InvalidResourceARN`.

The handler's own comment justifies only skipping the *existence* lookup (the model declares no `ResourceNotFoundException` for the listing) and then claims the member's remaining validation is the boundary validator's `@length`/`@pattern`; it says nothing about the region/kind gate, which is a fact of the request alone and is not a not-found condition.

## Evidence

The crate's rule, stated for every operation carrying one of these ARNs — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:103-111:

```
//! every region at once. That scope is not the listings' alone: an operation that takes
//! ONE of this service's resource ARNs acts only on the records of the region ITS request
//! was addressed to ([`arn_is_in_request_region`]), and only on resources of the KIND the
//! member that carried the ARN names. An ARN failing either — another region's segment, or
//! a resource type the member does not name — identifies no resource at THIS endpoint, so
//! it is refused as a fault in the resource IDENTIFIER: the common `ValidationException`
//! with [`INVALID_RESOURCE_ARN`] and the sentence for the way it failed
//! ([`INVALID_RESOURCE_ARN_MESSAGE`], [`UNEXPECTED_RESOURCE_TYPE_MESSAGE`]), composed in one
//! place ([`resolve_resource_arn`]), with nothing read and nothing written
```

A sibling carrying the same `ServerArn`-targeted member DOES call it — src/ops/get_hypervisor.rs:153-158:

```rust
        crate::state::resolve_resource_arn(
            &input.hypervisor_arn,
            &[crate::state::MintedResource::Hypervisor],
            ctx.parts(),
            GetHypervisorErrorModeled::ValidationException,
        )?;
```

and so do `UpdateHypervisor` (src/ops/update_hypervisor.rs:170-175), `DeleteHypervisor` (src/ops/delete_hypervisor.rs:157-162), `StartVirtualMachinesMetadataSync` (src/ops/start_virtual_machines_metadata_sync.rs:214-219), `PutHypervisorPropertyMappings` (src/ops/put_hypervisor_property_mappings.rs:247-252) and `AssociateGatewayToServer`'s `ServerArn` (src/ops/associate_gateway_to_server.rs:195-205).

The listing handler never reaches the helper — src/ops/list_virtual_machines.rs:207-224:

```rust
        // `HypervisorArn` is an optional FILTER on the listing, not a resource this
        // operation resolves: the model declares no `ResourceNotFoundException` for it
        // ... so an ARN the store holds no hypervisor for selects no machine and the listing is
        // empty rather than refused. The member's length and pattern are refused by the
        // boundary validator before `handle` runs.
        ...
        let page = store.page_of_virtual_machines(
            &region,
            input.hypervisor_arn.as_deref(),
```

and the filter is only an equality test — src/state.rs:2737-2741:

```rust
            |arn, machine| {
                arn_is_in_region(arn, region)
                    && machine.discovered_as_of(now)
                    && hypervisor_arn.is_none_or(|filter| machine.hypervisor_arn == filter)
            },
```

Test coverage: `tests/all/regional_listing_scope.rs:3-24` pins only the region scope of the *records* a listing reports ("a listing reports only the resources of the Region the listing request was addressed to"); it never presents an out-of-region or wrong-kind `HypervisorArn` as the filter. `tests/all/region_scope_is_an_arn_validation_fault.rs` and `tests/all/single_arn_scope_has_one_gate.rs` pin the gate for the single-ARN operations and do not drive `ListVirtualMachines`, so nothing pins this member either way.

## Steps to Reproduce

1. Create a gateway, import a hypervisor, associate the gateway, put property mappings and start a metadata sync, then wait past `METADATA_SYNC_SUCCEEDS_AFTER` so the hypervisor has an inventory (the `metadata_sync_over_the_wire` helpers do all of this).
2. Call `ListVirtualMachines` with `HypervisorArn` set to the gateway's ARN (resource type `gateway/…`, same region): observe HTTP 200 with an empty `VirtualMachines` array.
3. Call `GetHypervisor` with that very same ARN: observe HTTP 400 `ValidationException`, `ErrorCode` `InvalidResourceARN`, `Message` "The resource does not have the expected type."
4. Repeat step 2 with the hypervisor's own ARN rewritten to another region's segment (e.g. `eu-west-1`): again HTTP 200 with an empty list, where `DeleteHypervisor`/`UpdateHypervisor`/`StartVirtualMachinesMetadataSync` for the same string answer 400 `InvalidResourceARN` "The resource does not belong to the region."
