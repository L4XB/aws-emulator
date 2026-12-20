# Local additions to the Smithy model snapshot

`com-amazonaws-ram-amazonresourcesharing.json` in this directory is a snapshot of the
published Resource Access Manager model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit
there would be invisible to a reader of the crate's source and lost on the next refresh.

One member of this service is held to a constraint the published snapshot does not state.
It is declared in this crate's own source instead, from a small overlay model beside the
snapshot (`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no hand-written
schema, serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-xray-awsxray` and by
`services/service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice`, whose
overlay likewise restates an operation input whose enforced constraint is not the
published one.

## `ListPermissionsRequest$permissionType` is the service's own value check

- **What AWS does**: a permission listing ANSWERS a request whose `permissionType` filter
  is one of the names that member's own documentation gives the two populations — "`AWS` –
  returns only Amazon Web Services managed permissions", "`LOCAL` – returns only customer
  managed permissions", "`ALL` – returns both" — as well as the names the filter's own
  type declares, and refuses any other value with the service's own sentence, which names
  the value and the three values the type declares, rather than with a constraint clause
  from the request walk.
- **What the snapshot declares**: that member targets
  `com.amazonaws.ram#PermissionTypeFilter`, whose value set is `ALL`, `AWS_MANAGED` and
  `CUSTOMER_MANAGED`. Held to it, the request walk in front of the operation refuses a
  filtered listing the recorded service answers — so the normal way of listing one
  population is impossible — and words the refusal of a value that IS invalid as a
  constraint clause the service does not send.
- **Where it is declared**: `src/ops/types/list_permissions_types.rs`, which holds that
  operation's input type. It is generated from `local-additions.json`, which restates
  `ListPermissionsRequest` against the snapshot's own target shapes — so the page-size
  range of a `MaxResults`, the owner value set of a `ResourceOwner` and the status value
  set of a `PermissionStatus` are captured exactly as the snapshot spells them — with that
  one member targeting the snapshot's own `String`, so the value check is the service's.
  The value catalogue the handler admits is `PERMISSION_TYPE_FILTER_NAMES` and the
  refusal it words is `invalid_permission_type_filter_message`, both in `src/state.rs`
  beside the value constants.
- **What else is in the overlay**: only the shapes those members target, and only as much
  of each as codegen reads: each enum with its values, the integer with its range and the
  string. The published prose stays in the snapshot: the walk reads constraints, not
  documentation.

`tests/all/permission_type_filter_names.rs` pins both halves: the overlay against the
snapshot, declaration for declaration, so a restatement that drops a member, a bound or a
value fails here; and the wire, where every admitted name selects the population it names,
a value outside the set is refused in the service's own words, and the constraints the
overlay restated are still enforced.
