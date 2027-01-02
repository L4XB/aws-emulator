# Local additions to the Smithy model snapshot

`com-amazonaws-networkmonitor-networkmonitor.json` in this directory is a snapshot of the
published CloudWatch Network Monitor model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit
there would be invisible to a reader of the crate's source and lost on the next refresh
of the snapshot.

Two members of the probe a request describes are held to bounds DIFFERENT from the ones
the published snapshot states. The shapes that carry them are declared in this crate's
own source instead, from a small overlay model beside the snapshot
(`local-additions.json`), so the declaration is generated the same way every modelled
shape is — one member list, one set of constraint traits, no hand-written schema,
serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-savingsplans-awssavingsplan` and by
`services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend`.

Which bounds a request BODY is held to decides which answer a caller gets, because the
service refuses a body outside one of them at its front door (`src/service.rs`) before it
resolves anything the request names, while a value inside them is answered on the monitor
and the source subnet the request names.

## `Port` ends at `65535`, the last port of the port space

- **What AWS does**: a `destinationPort` of `65535` is accepted and answered on the
  probe's source subnet, `65536` is refused as a request body, and `0` is accepted —
  so the service holds the member to the port space a TCP/UDP port number is drawn from
  (`0` through `65535`) and not to the documented `1` through `65536`.
- **What the snapshot declares**: `@range(min: 0, max: 65536)` on `Port`, one past that
  ceiling. Held to it, the front door serves a port no port space holds and the handler
  would store it on a probe.
- **Where it is declared**: `Port` in `local-additions.json` with
  `@range(min: 0, max: 65535)`; `crate::state::MAX_DESTINATION_PORT` mirrors that
  ceiling for the record `UpdateProbe` merges a request into.

## `PacketSize` carries no published range on the wire

- **What AWS does**: a `packetSize` of `55` — below the snapshot's minimum — gets past the
  body verdict and is answered on the resources the request names (the monitor a
  `CreateProbe` would attach the probe to, then the probe's source subnet), while `0` is
  refused as a request body. So the bound the service holds the member to is that a packet
  size is a positive number of bytes, not the documented `56` through `8500`.
- **What the snapshot declares**: `@range(min: 56, max: 8500)` on `PacketSize`. Held to it,
  the front door refuses bodies the service serves, so a caller probing the documented
  limits is told its body is invalid instead of being told that the monitor it named does
  not exist or that its source subnet was not found.
- **Where it is declared**: `PacketSize` in `local-additions.json` with `@range(min: 1)`.

## What else is in the overlay

Only the shapes the three probe-carrying inputs (`CreateMonitorInput`, `CreateProbeInput`,
`UpdateProbeInput`) target, and only as much of each as codegen reads: `ProbeInput`,
`CreateMonitorProbeInput` and its list, `ResourceName`, `ProbeId`, `Arn`, `Destination`,
`AggregationPeriod`, the `Protocol` and `ProbeState` enums, and `TagMap` with its key and
value shapes. Every one of those restates the snapshot's own members, targets, HTTP
bindings (`@httpLabel` on `monitorName` and `probeId`), `@required` markings and
constraint traits, so the two numeric ranges above are the only things that differ.

`tests/all/probe_body_bounds.rs` pins both on the wire — which values each operation that
carries a probe admits, and which answer a value outside them gets. If the snapshot is
ever refreshed with the ranges the service enforces, the local declarations should give
way to it: drop the `model = …` argument from the declarations in
`src/ops/types/create_monitor_types.rs`, `src/ops/types/create_probe_types.rs` and
`src/ops/types/update_probe_types.rs` and delete the overlay.
