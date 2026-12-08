Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7

# An accepted UpdateRequesterGateway change is never recorded in the gateway's update ledger, so ListUpdates reports no GATEWAY_CONFIG_UPDATE for a requester gateway

_Filed: 2026-12-08T21:04:15Z_
_Operation: UpdateRequesterGateway | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateRequesterGateway` accepts an asynchronous change to a gateway's own configuration: it writes the new `description`, moves the record to `PENDING_UPDATE` and sets `settles_at` so the clock owes it `ACTIVE` again. It then returns without ever appending a record to the gateway's update ledger.

The crate states that an accepted change of exactly this kind IS a ledger record, and its sibling `UpdateResponderGateway` — the other gateway-configuration change, with the same `PENDING_UPDATE`/`settles_at` shape — calls `store.record_update(..., UPDATE_TYPE_GATEWAY_CONFIG, ...)`. `UpdateRequesterGateway` skips that one call.

The observable consequence is on `ListUpdates`, which is addressed to a gateway of EITHER kind (`store.gateway_exists` consults both maps): a requester gateway that has taken configuration changes answers `ListUpdates` with an empty page, and `?type=GATEWAY_CONFIG_UPDATE` on a requester gateway can never report anything, while the identical call on a responder gateway reports the change. The ledger is the only place this service records that a change was accepted and whether it has committed, so for a requester gateway that history is lost.

## Evidence

The accepted change, with no ledger append — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_requester_gateway.rs:246-270:
```
        let mut configured = false;
        if input.description.is_some() {
            gateway.description = input.description;
            configured = true;
        }
...
        if configured {
            gateway.updated_at = now;
            // The gateway is in service, so the change is applied to a live gateway:
            // this call reports the update as pending, and the clock owes the gateway
            // its way back into service.
            gateway.status = crate::state::GATEWAY_STATUS_PENDING_UPDATE.to_string();
            gateway.settles_at = Some(now + crate::state::PROVISIONING_DELAY);
        }
...
        Ok(UpdateRequesterGatewayOutput {
            gateway_id: gateway.gateway_id.clone(),
            status: gateway.status.clone(),
        })
```

The sibling that does record it — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_responder_gateway.rs:380-390:
```
        let update_id = store.record_update(
            &input.gateway_id,
            crate::state::UPDATE_TYPE_GATEWAY_CONFIG,
            crate::state::Change {
                token: Some(key),
                fingerprint: Some(fingerprint),
                ..crate::state::Change::default()
            },
            crate::state::UPDATES_RETAINED_PER_GATEWAY,
            now,
        );
```

The rule the crate states — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:5-11:
```
//! A change to a gateway, to a link one of its ends is, or to a routing rule of
//! such a link, applies ASYNCHRONOUSLY: the call that asks for it returns once the
//! change is accepted, and the change commits a span later. An update is the
//! record of one such accepted change — what kind it was, which resource it was
//! accepted on, when it was accepted and whether it has committed — so
//! `ListUpdates` answers from the ledger rather than from a reading of the
//! resources, which says nothing about changes that have already committed.
```
and services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:24-25:
```
/// `UpdateType` member: a change to a gateway's own configuration.
pub const UPDATE_TYPE_GATEWAY_CONFIG: &str = "GATEWAY_CONFIG_UPDATE";
```

The test suite asserts the same rule but never drives this operation — services/service-com-amazonaws-rtbfabric-rtbfabric/tests/all/gateway_updates.rs:6-10:
```
//! The rules under test are about state, not about one recorded request. Every
//! call this service accepts that changes a gateway, a link one of its ends is,
//! or a routing rule of such a link mints an `updateId` and records the change on
//! the gateway it was addressed to;
```
Its table (tests/all/gateway_updates.rs:335-462) covers UpdateLink, UpdateLinkModuleFlow, PutLinkFlows, UpdateLinkRoutingRule and UpdateResponderGateway — `UpdateRequesterGateway` is absent, and no other test in the crate reads a requester gateway's ledger.

ListUpdates accepts a requester gateway — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/list_updates.rs:199 (`if !store.gateway_exists(&input.gateway_id)`) with services/service-com-amazonaws-rtbfabric-rtbfabric/src/state.rs:744-747:
```
    pub fn gateway_exists(&self, gateway_id: &str) -> bool {
        self.requester_gateways.contains_key(gateway_id)
            || self.responder_gateways.contains_key(gateway_id)
    }
```

## Steps to Reproduce

1. POST /requester-gateway to create a requester gateway; wait for its status to settle to ACTIVE.
2. POST /requester-gateway/{gatewayId}/update with {"clientToken":"t1","description":"changed"} — the response reports status PENDING_UPDATE, i.e. the change was accepted and is in flight.
3. GET /gateway/{gatewayId}/updates — `updates` is empty.
4. GET /gateway/{gatewayId}/updates?type=GATEWAY_CONFIG_UPDATE — still empty, and remains empty after the change commits.
5. Repeat steps 1-4 against a responder gateway via POST /responder-gateway/{gatewayId}/update: that path records a GATEWAY_CONFIG_UPDATE which ListUpdates reports, showing the requester path skips the ledger append its sibling makes.
