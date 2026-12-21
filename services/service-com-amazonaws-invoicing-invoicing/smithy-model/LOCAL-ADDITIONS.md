# Local additions to the Smithy model snapshot

`com-amazonaws-invoicing-invoicing.json` in this directory is a snapshot of the published
AWS Invoicing model and is kept EXACTLY as shipped: it is a third-party artefact consumed
at build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a
reader of the crate's source and lost on the next refresh of the snapshot.

`local-additions.json` beside it is the overlay model such an edit would otherwise have
to be made in: a shape declared there is generated the same way every modelled shape is —
one member list, one set of constraint traits, no hand-written schema, serializer or
validator. The same mechanism is used by
`services/service-com-amazonaws-iot-awsiotservice`
(`smithy-model/local-additions.json` + `src/ops/types/delete_v2_logging_level_types.rs`)
and by `services/service-com-amazonaws-ssm-amazonssm`.

## The one local addition: the create's boundary request

The overlay carries one shape: `CreateProcurementPortalPreferenceRequest`, restated so its
`ProcurementPortalName` member admits the set the service SERVES.

The set a request is held to and the set its refusal advertises are one and the same thing
— the member's enum constraint, which the boundary walk enforces and `src/service` renders
into the AWS constraint-violation message (`Member must satisfy enum value set: [...]`). So
a request read against the snapshot's shared enum would both accept a value the service
serves no portal for and advertise a set the service does not serve. What this service
serves on this request is the four procurement portals — `ZIP`, `SAP_BUSINESS_NETWORK`,
`JAGGAER`, `COUPA`, in that order, which is the order a refusal states them in — while the
snapshot declares one value besides, `CUSTOM`, which names no procurement portal at all.

- `smithy-model/local-additions.json` restates the request against that value set and is
  otherwise the snapshot's own declaration of it: the same members, the same targets and the
  same constraint traits, with every shape those targets reach restated too, so the overlay
  is a model in its own right and no constraint is lost in the move.
- `src/ops/types/create_procurement_portal_preference_request.rs` — a HAND-WRITTEN module
  (a file at a generated path without the `@generated` marker, declared from
  `src/ops/types_local/mod.rs`) — generates `CreateProcurementPortalPreferenceInput` from
  it, so `src/ops/create_procurement_portal_preference.rs` takes its `Input` and
  `INPUT_SCHEMA` from the overlay's declaration without naming it. The generated
  `types/create_procurement_portal_preference_types.rs` keeps the operation's OUTPUT, which
  the snapshot declares as the service answers it.
- `src/ops/types/procurement_portal_value_set.rs` — hand-written for the same reason — holds
  the crate's reading of the shared enum: `CUSTOM` names NO procurement portal (it asks for
  an event per matching e-invoice "instead of delivering e-invoices to a procurement
  portal"), so the portal catalog `ListProcurementPortals` reports, the suppliers
  `ListProcurementPortalSuppliers` walks, the `PortalIdentifier` resolution in `src/state.rs`
  and the set the create admits are all built on `PROCUREMENT_PORTAL_NAMES`, the enum's
  values minus that one. Its own `#[cfg(test)]` test pins that partition against the
  rendered value set, so a refreshed snapshot cannot leave the two disagreeing.
- The members that configure a portal CONNECTION, which the snapshot documents as
  unsupported for a `CUSTOM` preference, are still refused by one rule every write of a
  preference reaches (`crate::state::check_custom_preference_members`), beside the contact
  rule both writes state (`crate::state::check_contacts`): those rules are keyed on the value
  a write reads rather than on the operation.

`tests/all/overlay_follows_the_snapshot.rs` checks this overlay against the snapshot shape by
shape: every shape it restates must match the snapshot's own declaration (documentation
aside), and `ProcurementPortalName` must be the snapshot's set minus the one value that names
no portal. A failing case there after a snapshot refresh means the shape has to be RE-COPIED
out of the refreshed snapshot — not that the assertion should be relaxed; the one difference
the overlay is allowed to carry is the narrowed value set, and it is stated in that suite and
nowhere else.

`tests/all/portal_value_set_advertised.rs` reads the value set out of this overlay and asserts
the refusal advertises it in the order declared here, that every value it holds is
accepted by a create, and that a value the snapshot declares and the overlay does not is
refused; beside it `tests/all/aws_supported_procurement_portals.rs` (which portal a write
accepts and a read reports), `tests/all/portal_set_governs_every_portal_surface.rs` (the
catalog and the `PortalIdentifier` resolution) and
`tests/all/custom_procurement_portal_preference.rs` (that the refusal of a create is about the
value the request names and not the members stated beside it, and that a preference holding
that value still follows its own member rules on an update) drive the same set over the wire.
