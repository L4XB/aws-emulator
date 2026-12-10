Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# The single-ARN gate suite says crate::state::MintedResource names "the two types this service mints", while that enum declares three and the store mints vm/<id> ARNs

_Filed: 2026-12-10T13:50:42Z_
_Operation: GetGateway | Class: validation_

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The region/resource-type scope of one ARN is decided in a single place (`crate::state::resolve_resource_arn`), which classifies an ARN's resource-type segment through `crate::state::MintedResource`. That enum has THREE kinds — gateway, hypervisor and virtual machine — and the store really mints a `vm/<id>` ARN for the third (`mint_resource(MintedResource::VirtualMachine, region)`).

The suite that pins that gate, `tests/all/single_arn_scope_has_one_gate.rs`, documents its local `Kind` enum as "the two types this service mints (`crate::state::MintedResource`)". That cites the crate's own enum for a count the enum contradicts: it names three types, not two. The suite's own two-variant `Kind` is consistent with the sentence, so what is wrong is the claim about `MintedResource`, not the table.

The consequence is not cosmetic for a maintainer: `Kind::other()` is what builds this suite's wrong-resource-type row, and because `Kind` has only the two variants the comment asserts exist, the row can never present a `vm/...` ARN to the gate — the third classification `resolve_resource_arn` makes (and which the tagging members legitimately accept, `MintedResource::EVERY_KIND`) is invisible here, and a reader who trusts the sentence is told there is no third kind that could ever need a row. The fix is to state what `Kind` really spans (the two kinds these cases' members name) and stop attributing that count to `MintedResource`, or to grow the enum to the three kinds the cited enum declares.

## Evidence

The claim, naming the crate enum it miscounts — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/single_arn_scope_has_one_gate.rs:78-85`:
```
/// The resource-type segment of the ARN the member under test carries, and the segment that
/// makes an ARN name the OTHER kind — the two types this service mints
/// (`crate::state::MintedResource`), as they appear in a minted ARN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gateway,
    Hypervisor,
}
```

The enum it cites, which says three and declares three — `src/state.rs:1850-1862`:
```
/// The kinds of resource this store MINTS an ARN for: the three resource types of this
/// service's ARNs, as the `gateway`, `hypervisor` and `vm` of
/// `arn:aws:backup-gateway:<region>:<account>:<type>/<id>`.
///
/// A kind rather than the resource-type string wherever the store has to pick the mint
/// sequence or the id prefix that goes with it, so the mapping is exhaustive at compile
/// time and no caller can ask for a type this store does not mint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MintedResource {
    Gateway,
    Hypervisor,
    VirtualMachine,
}
```

That the third kind really is minted (so "two types this service mints" is false, not merely loose) — `src/state.rs:2660`:
```
                let (_, arn) = self.mint_resource(MintedResource::VirtualMachine, region);
```
and `src/state.rs:3566` (`MissingResource::VirtualMachine`, the refusal arm for a `vm/<id>` ARN that names no record).

The gate the suite is about, which classifies all three — `src/state.rs:3737-3740`:
```
    arn_resource_type(arn)
        .and_then(MintedResource::for_resource_type)
        .filter(|kind| kinds.contains(kind))
        .ok_or_else(|| refusal(UNEXPECTED_RESOURCE_TYPE_MESSAGE))
```
with `MintedResource::for_resource_type` mapping `GATEWAY_RESOURCE_TYPE`, `HYPERVISOR_RESOURCE_TYPE` and `VIRTUAL_MACHINE_RESOURCE_TYPE` (`src/state.rs:1871-1878`).

The row builder that can only produce two of them — `tests/all/single_arn_scope_has_one_gate.rs:96-102`:
```
    /// The kind the member under test does NOT name, for the wrong-type row.
    fn other(self) -> Kind {
        match self {
            Kind::Gateway => Kind::Hypervisor,
            Kind::Hypervisor => Kind::Gateway,
        }
    }
```

Test coverage of the same rule that DOES span three kinds, showing the count is the comment's error and not the service's: `tests/all/regional_single_resource_scope.rs:155-157` ("Every operation of this service that resolves a single ARN") drives gateway, hypervisor AND virtual-machine rows (`GetVirtualMachine` at :304, the `TagResource`/`UntagResource`/`ListTagsForResource` machine rows at :309-324), and `tests/all/minted_resource_id_form.rs:25` checks "each minted id checked against EVERY kind's form".

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/single_arn_scope_has_one_gate.rs:78-80` and read the doc of the local `Kind` enum: "the two types this service mints (`crate::state::MintedResource`)".
2. Open the enum it names, `src/state.rs:1850-1862`: its own doc says "the three resource types of this service's ARNs, as the `gateway`, `hypervisor` and `vm`" and it declares `Gateway`, `Hypervisor`, `VirtualMachine`.
3. Confirm the third kind is really minted: `grep -n 'MintedResource::VirtualMachine' src/state.rs` returns the mint at `:2660` (`self.mint_resource(MintedResource::VirtualMachine, region)`), the `missing()` arm at `:1887`, and `EVERY_KIND` at `:1867`.
4. Confirm the gate under test classifies all three: `src/state.rs:3737-3740` resolves through `MintedResource::for_resource_type`, whose match arms (`:1871-1878`) include `VIRTUAL_MACHINE_RESOURCE_TYPE`.
5. Note the effect on the suite: `Kind::other()` (`tests/all/single_arn_scope_has_one_gate.rs:96-102`) is the only source of the wrong-resource-type row, so with two variants no case here presents a `vm/...` ARN, and the sentence tells a maintainer no third kind exists to add.
