Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 75bedaf4b816b87384453e530d5204e08b28d76b

# shared_types.rs counts "the five macros" twice while the module declares seven, so its own removal instruction leaves two behind

_Filed: 2026-12-07T15:00:46Z_
_Operation: ListCodegenJobs | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `75bedaf4b816b87384453e530d5204e08b28d76b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/shared_types.rs` opens with a hand-written block that explains why four output shapes (`Component`, `Theme`, `CodegenJob`, `CodegenJobSummary`) have their schemas written out by local `macro_rules!` instead of by `#[smithy_macros::smithy(shape = ...)]`, and it states the number of those macros twice — once to justify where `CodegenJobSummary` lives (the shape `ListCodegenJobs` reports, which the block itself says would otherwise live in `list_codegen_jobs_types`), and once as a REMOVE-THIS-BLOCK instruction naming exactly what to delete.

Both statements say five. The module declares SEVEN `macro_rules!` items. The count is a census of the code immediately under it, and the code contradicts it: `write_present_member!` and `member_value!` (both plainly later extractions out of `schema_and_codec_for!`, since they are only ever invoked from inside its expansion) are not accounted for. Following the file's own removal instruction literally — "delete the five macros and the four `schema_and_codec_for!` blocks" — leaves two macro definitions behind with no remaining call sites, which is the opposite of what the instruction is for: it exists precisely so the whole workaround can be removed cleanly once `vendor/smithy-macros` learns `@timestampFormat`.

The same sentence also asserts that "the five macros below are what carries the format", while only `schema_for!` attaches `with_timestamp_format` (shared_types.rs:104-105); the other six carry no format at all. Nothing on the wire changes, which is why this is LOW — but the block is the only place in the crate that records what this hand-written workaround consists of and how to retire it, and it is now wrong about both.

## Evidence

The claim, stated twice — services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/types/shared_types.rs:34-36:
```
// `CodegenJobSummary` is reached by one operation only, so by this module's own rule it
// would live in `list_codegen_jobs_types`; it is here because the five macros below are
// what carries the format, and they are local to this module.
```
and shared_types.rs:46-52:
```
// REMOVE THIS BLOCK when the vendored codegen learns `smithy.api#timestampFormat`: the
// fix belongs there, not here, because every `@timestampFormat` member of every service
// has the same defect and `vendor/` is outside what a fix may change. Once
// `vendor/smithy-macros` emits `with_timestamp_format`, delete the five macros and the
// four `schema_and_codec_for!` blocks and put `#[smithy_macros::smithy(shape = ...)]`
// back on the four structs — `tests/all/component_wire_fidelity.rs` pins the wire form,
// so it fails if the attribute does not carry it.
```

The code under it declares SEVEN, not five — same file:
```
  56: macro_rules! shape_type_for {
  92: macro_rules! schema_for {
 124: macro_rules! write_member {
 188: macro_rules! read_member {
 256: macro_rules! schema_and_codec_for {
 318: macro_rules! write_present_member {
 331: macro_rules! member_value {
```
(The "four `schema_and_codec_for!` blocks" half of the same sentence IS right: the invocations are at shared_types.rs:500, 599, 785 and 1093.)

The two unaccounted macros are reachable only from inside `schema_and_codec_for!`'s own expansion, so deleting "the five macros" would strand them — shared_types.rs:283-285 and 308-310:
```
                $(
                    write_present_member!(s, self, Self::$cname, $field, $presence, $($kind)+);
                )+
```
```
                Ok(Self {
                    $( $field: member_value!($field, $wire, $presence) ),+
                })
```

And the "what carries the format" half is carried by ONE of them, not five — shared_types.rs:103-105:
```
        // The one call the vendored codegen omits; see the note above.
        .with_timestamp_format(::aws_smithy_schema::traits::TimestampFormat::DateTime)
```

Test coverage: `tests/all/component_wire_fidelity.rs` is the suite this block names as the one that pins the wire form the macros produce; it checks the rendered timestamps, not the block's census, so nothing fails today on the miscount. `tests/all/seam_list_states_the_code.rs` shows the crate does check prose counts against the code they count (`NUMBER_WORDS` at seam_list_states_the_code.rs:78-87 is used at line 152 to verify `src/service.rs`'s "Five opt-in seams" header against the bullets under it) — this block is simply outside that suite's reach, which is why it drifted.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/types/shared_types.rs and read the header block at lines 14-52; note it says "the five macros below" (line 35) and "delete the five macros and the four `schema_and_codec_for!` blocks" (lines 49-50).
2. Count the macro definitions the block is counting: `grep -n '^macro_rules!' src/ops/types/shared_types.rs` reports seven — lines 56, 92, 124, 188, 256, 318, 331.
3. Follow the removal instruction literally: delete the first five (`shape_type_for!`, `schema_for!`, `write_member!`, `read_member!`, `schema_and_codec_for!`) plus the four invocations. `write_present_member!` (line 318) and `member_value!` (line 331) remain with no call sites.
4. Check the second half of the same claim: only `schema_for!` attaches `.with_timestamp_format(...)` (line 105), so "the five macros below are what carries the format" is wrong about six of them.
