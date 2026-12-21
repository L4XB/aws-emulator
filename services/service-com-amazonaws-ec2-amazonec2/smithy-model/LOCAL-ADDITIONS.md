# Local additions to the Smithy model snapshot

`com-amazonaws-ec2-amazonec2.json` in this directory is a snapshot of the
published Amazon EC2 model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there
would be invisible to a reader of the crate's source and lost on the next
refresh.

The service answers two shapes with an element the snapshot declares nowhere on
them. Both are declared in this crate's own source instead, from the small
overlay model `local-additions.json` beside the snapshot, so each declaration is
generated the same way every modelled shape is — one member list, one set of
wire traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-cloudfront-cloudfront2020-05-31`
(`smithy-model/local-additions-distribution-summary.json` +
`src/ops/types/distribution_summary_wire.rs`) and by
`services/service-com-amazonaws-xray-awsxray`.

## `Host$RebootMigration`

- **What AWS does**: `DescribeHosts` answers an allocated Dedicated Host with a
  `rebootMigration` element beside `hostMaintenance`, valued `on` or `off` — how
  EC2 moves the host's instances off it when the host needs maintaining. A
  recorded describe of a host allocated without asking for maintenance carries
  it as `off`.
- **What the snapshot declares**: `com.amazonaws.ec2#Host` without it, so the
  element could not be serialized at all — the schema a response is written
  against is generated from the model's member list.
- **Where it is declared**: `src/ops/types/describe_hosts_types.rs`, naming
  `local-additions.json`. What the element HOLDS is derived from the host's own
  `HostMaintenance` by `crate::state::dedicated_host_reboot_migration`, the one
  writer of the record's derived members, so the two words cannot disagree.
- **What else is in the overlay**: only the shapes this shape's members target,
  and only as much of each as codegen reads — the enums their values, the lists
  their member target and element name, the structures their kind alone (each is
  declared from the snapshot in its own types module, which is what serializes
  it).

## `DhcpOptions$Type`

- **What AWS does**: every `dhcpOptionsSet` item carries a `type` element — the
  kind of option set it is, `vpc` for a set of the VPC API.
- **What the snapshot declares**: `com.amazonaws.ec2#DhcpOptions` with
  `ownerId`, `tagSet`, `dhcpOptionsId` and `dhcpConfigurationSet` only.
- **Where it is declared**: `src/ops/types/shared_types.rs`, naming
  `local-additions.json`. The value is carried on the stored record by both
  writers of an option set
  (`crate::state::ComAmazonawsEc2Amazonec2State::insert_dhcp_options` and
  `::default_dhcp_options_id`, from `crate::state::DHCP_OPTIONS_TYPE_VPC`), so a
  describe reports what state holds.

`tests/all/local_model_additions.rs` pins the overlay against the snapshot,
declaration for declaration, so a restatement that drops a member, renames one on
the wire or changes a target fails — and so does a snapshot refresh that finally
declares either element, which is the signal to delete the overlay and go back to
the snapshot's own shape. The wire halves are pinned by
`tests/all/dedicated_host_capacity.rs` and `tests/all/dhcp_options.rs`.
