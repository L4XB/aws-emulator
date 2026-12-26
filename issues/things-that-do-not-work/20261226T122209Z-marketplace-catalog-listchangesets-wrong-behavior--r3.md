Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 63f30af41b8f7a1558278b95daa8420531d98433

# boundary_judged_shapes.rs says "Four members" and "the four skip_validation entries" while it declares three and its own fourth bullet disclaims itself

_Filed: 2026-12-26T12:22:09Z_
_Operation: ListChangeSets | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `63f30af41b8f7a1558278b95daa8420531d98433`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/boundary_judged_shapes.rs` is the crate's authoritative record of WHICH members this service judges in a handler instead of at the dispatch boundary — the test suite `handler_judged_shape_members.rs` names that file as the place the fact is recorded. Its module doc states the count as FOUR, twice, but:

1. the fourth bullet it lists (`Sort$SortOrder`) explicitly says the member is NOT handler-judged ("keeps its modelled enum, which the boundary enforces"), contradicting the sentence that introduced it;
2. the code under the doc declares only THREE `skip_validation` entries (`Entity`: `["Type", "Identifier"]`, `Sort`: `["SortBy"]`), so the doc's refresh instruction ("the four `skip_validation` entries above are dropped from it") names a fourth entry that does not exist and would mislead whoever re-renders `shared_types.rs` after a model update;
3. the crate's own end-to-end suite for exactly this class counts three.

The census is the thing a maintainer re-applies after a `@generated` refresh, so a count that is one too high is a census that cannot be checked off against the code.

## Evidence

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs:12 — "//! Four members of these two shapes are such members:"

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs:26 — "//! * `Sort$SortOrder` keeps its modelled enum, which the boundary enforces." (i.e. the fourth "such member" is by its own words not one)

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs:29-31 — "which carries no record of which members a handler judges, so the four `skip_validation` entries above are dropped from it — and with them the 422 those members are refused with."

The code directly under it declares three, not four:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs:50-53 — `#[smithy_macros::smithy(shape = "com.amazonaws.marketplacecatalog#Entity", skip_validation = ["Type", "Identifier"])]`
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs:60-63 — `#[smithy_macros::smithy(shape = "com.amazonaws.marketplacecatalog#Sort", skip_validation = ["SortBy"])]`

The crate's own suite for this class, which names that file as the record, counts three:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/handler_judged_shape_members.rs:13-14 — "//! Three members are such members, and all three are outside what their modelled //! `@pattern` admits:" (bullets: `Entity$Type`, `Entity$Identifier`, `Sort$SortBy` — no `Sort$SortOrder`)
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/handler_judged_shape_members.rs:26-30 — "WHICH members those are is a fact about this service … so it is recorded in the crate's own source (`src/ops/types/boundary_judged_shapes.rs` …)"

Handler side confirming `SortOrder` is never handler-judged: services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_change_sets.rs:236-240 — "// `Sort$SortOrder` is a modelled enum, already refused at the boundary // if it carried anything else; its documented default is DESCENDING."

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/boundary_judged_shapes.rs and read line 12: "Four members of these two shapes are such members".
2. Read bullet four at line 26: `Sort$SortOrder` "keeps its modelled enum, which the boundary enforces" — so it is not a handler-judged member.
3. Read lines 50-63: only two `skip_validation` lists are declared, naming three members in total (`Type`, `Identifier`, `SortBy`).
4. Read line 30: the refresh instruction tells the next maintainer to restore "the four `skip_validation` entries above"; only three exist.
5. Compare with tests/all/handler_judged_shape_members.rs:13, which names the same file as the record of which members these are and states "Three members are such members".
