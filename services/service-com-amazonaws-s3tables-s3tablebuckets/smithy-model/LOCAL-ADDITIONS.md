# Local additions to the Smithy model snapshot

`com-amazonaws-s3tables-s3tablebuckets.json` in this directory is a snapshot of
the published Amazon S3 Tables model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an
edit there would be invisible to a reader of the crate's source and lost on the
next refresh.

AWS answers one of this service's reads with a member set NARROWER than that
snapshot declares: two members the snapshot marks `@required` are absent from the
recorded body. That shape is declared in this crate's own source instead, from a
small overlay model beside the snapshot (`local-additions.json`), so the
declaration is generated the same way every modelled shape is — one member list,
one set of constraint traits, no hand-written schema or serializer. The same
mechanism is used by
`services/service-com-amazonaws-applicationsignals-applicationsignals`
(`smithy-model/local-additions.json` + `src/ops/types/recurrence_rule_types.rs`)
and by `services/service-com-amazonaws-codeconnections-codeconnections-20231201`.

## `GetTableResponse.modifiedAt` and `.modifiedBy` on a table nothing has modified

- **What AWS does**: a table's modification stamp stands for a modification that
  actually happened. `GetTable` on a table that still stands as its `CreateTable`
  left it is answered 200 with a body carrying NEITHER `modifiedAt` nor
  `modifiedBy`; the pair appears together once something has changed the table —
  a rename, a metadata-location update, a metadata commit — and `modifiedBy` is
  then the account that made that change. Recorded in the
  `simparity-behavioral-aws-v1` corpus, whose check
  `s3tables.s3t-rename-table-moves-the-name-and-keeps-the-table-arn` grades the
  rename's stamp on the pair being ABSENT from the read before it.
  `ListTables` is the other view of the same record and keeps its own shape: a
  `TableSummary.modifiedAt` is answered on every row and never says WHO changed
  the table, and the recorded listings carry it for freshly created tables, so a
  row reports the instant the record last changed — the create's until something
  modifies the table.
- **What the snapshot declares**: `GetTableResponse` with `modifiedAt` (target
  `smithy.api#Timestamp`, `@timestampFormat("date-time")`) and `modifiedBy`
  (target `AccountId`, `@length(12, 12)`, `@pattern("^[0-9].*$")`) both
  `@required`, beside the thirteen other members.
- **Where it is declared**: `src/ops/types/get_table_types.rs`, generated from
  `local-additions.json`, which restates the shape with those two members
  optional and against the snapshot's own targets, so every length, pattern and
  enum value set is captured exactly as the snapshot spells it. What the members
  CARRY is `crate::state::Table::modification`, which a create leaves unset and
  `Table::record_modification` is the one place that writes.

## What else is in the overlay

Only the shapes those members target, and only as much of each as codegen reads:
the strings with their length and pattern, the two enums with their value sets,
the namespace list with its element target. `ManagedTableInformation` is reached
only as a member target, where codegen takes the member list from the member's
own Rust type — generated from the snapshot, in `src/ops/types/get_table_types.rs`
— so the overlay declares it as the structure it is and restates no member of it.

`tests/all/table_modification_stamp.rs` pins both halves: the member set a read
answers before and after every class of write that changes one record, beside
the listing row of the same table, and — in
`the_local_additions_overlay_restates_the_snapshot_but_for_the_modification_pair`
— that the overlay restates the snapshot in everything else. If the snapshot is
ever refreshed without those two `@required` traits, the local declaration should
give way to the modelled shape.
