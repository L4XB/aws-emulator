Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: d669a7cb0a7eeab283f6e931d23c7c3adf55fefc

# AssociateGatewayToServer's own module doc states the ServerArn is resolved before the GatewayArn, while the handler and the store it calls resolve the gateway first

_Filed: 2026-12-10T08:39:23Z_
_Operation: AssociateGatewayToServer | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d669a7cb0a7eeab283f6e931d23c7c3adf55fefc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler file for `AssociateGatewayToServer` opens by stating the resolution order of the two ends of the link: the `ServerArn` in the hypervisor map FIRST, then the `GatewayArn` in the gateway map. The code under that doc does the opposite, and so does the store method it calls — whose own doc makes the order normative, not incidental, precisely because it decides WHICH end a refusal names when neither end resolves.

The order is observable: for a request whose `GatewayArn` names no stored gateway AND whose `ServerArn` names no stored hypervisor (both well-formed ARNs of this endpoint's region and of the right resource types), the handler doc promises the hypervisor half is resolved first — so `ResourceNotFoundException` / `ErrorCode` `HypervisorNotFound` / "The hypervisor is not found." — while the code answers `ResourceNotFoundException` / `ErrorCode` `GatewayNotFound` / "The specified gateway was not found.".

The same file contradicts itself a second time: the inline comment immediately above the ARN gate says the two ends are gated "in the order the store resolves them", and the loop under it puts the GATEWAY first — i.e. the inline comment agrees with the store and disagrees with the module doc three screens above it. One of the two statements in this one file is wrong about what the operation does.

No test pins the both-ends-missing answer, so nothing in the crate resolves the contradiction: every row of the negative table in `gateway_server_association.rs` keeps one end live.

## Evidence

The handler's module doc states server-then-gateway — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/associate_gateway_to_server.rs:5-8:

    //! Links a stored gateway to a stored hypervisor: the `ServerArn` is resolved in the
    //! hypervisor map, the `GatewayArn` in the gateway map, and the link is persisted on the
    //! gateway record

The inline comment in the same file says the gate follows the STORE's order — .../src/ops/associate_gateway_to_server.rs:192-198:

    // ... The two ends are asked in the order the store
    // resolves them, so the scope cannot change which end an answer is about, and both
    // are settled before the store is asked anything.
    for (arn, kind) in [
        (&input.gateway_arn, crate::state::MintedResource::Gateway),
        (&input.server_arn, crate::state::MintedResource::Hypervisor),
    ] {

The store resolves the GATEWAY first, and its doc says so explicitly — .../src/state.rs:2245-2246:

    /// gateway or a server this service does not have is refused and NOTHING is written
    /// ... The
    /// gateway is resolved first, so a request that names neither is answered for the
    /// gateway — one answer, not one that depends on which map was consulted first.

.../src/state.rs:2269-2275:

    if !self.gateways.contains_key(gateway_arn) {
        return Err(AssociationRefusal::NoSuchGateway);
    }
    let server = self
        .hypervisors
        .get(server_arn)
        .ok_or(AssociationRefusal::NoSuchServer)?;

and the handler maps that arm to the gateway refusal — .../src/ops/associate_gateway_to_server.rs:234-239:

    crate::state::AssociationRefusal::NoSuchGateway => {
        missing_resource(crate::state::MissingResource::Gateway)
    }
    crate::state::AssociationRefusal::NoSuchServer => {
        missing_resource(crate::state::MissingResource::Hypervisor)
    }

Test coverage: the negative table in .../tests/all/gateway_server_association.rs:398-449 always keeps one end live ("a gateway that was never created" pairs with the live `server_arn`; "a server that was never imported" pairs with the live `gateway_arn`), so no case exercises both ends missing and nothing pins which refusal that request takes.

## Steps to Reproduce

1. Start the emulator and address the backup-gateway endpoint in region us-east-1 (the harness region).
2. Create nothing: no gateway and no hypervisor need exist.
3. Call AssociateGatewayToServer with GatewayArn = arn:aws:backup-gateway:us-east-1:<account>:gateway/bgw-0000000000000777 (never created) and ServerArn = arn:aws:backup-gateway:us-east-1:<account>:hypervisor/hype-11111111 (never imported) — both well-formed ARNs of this region naming the kind each member names, so both pass crate::state::resolve_resource_arn.
4. Observe the refusal: ResourceNotFoundException with ErrorCode `GatewayNotFound` and message "The specified gateway was not found.".
5. Compare with the operation's own module doc at src/ops/associate_gateway_to_server.rs:5-8, which states the ServerArn is resolved in the hypervisor map before the GatewayArn is resolved in the gateway map — i.e. it promises `HypervisorNotFound` / "The hypervisor is not found." for this request.
