Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# The remove-record family's sibling censuses each name one of two counterparts, and the completeness suite that forbids that does not cover the family

_Filed: 2026-12-08T12:54:34Z_
_Operation: DeleteForm | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` factors the same per-kind rule (remove the record, then release the client tokens that named it) into three methods — `remove_component`, `remove_form` and `remove_theme` — and two of them document that rule by naming WHICH sibling does the same thing. Both censuses are short by one member: `remove_form` names only `remove_component`, and `remove_theme` names only `remove_component`; neither names the other. So a reader or editor of the form half of the store is told the family has two members, and a reader of the theme half the same, while the file defines three.

This crate has a suite whose whole purpose is to forbid exactly that — `tests/all/sibling_census_completeness.rs` — and it does not cover this family. Its `FAMILIES` constant is a hand-typed list of three families (the miss classifiers, the name lookups and the mutable lookups) while the suite's own prose states that the rows span "every per-kind family of this store", and its only census check fires on docs containing the word "counterpart", which neither of the two remove docs uses. So the family with the short censuses is checked by nothing, and the suite's stated scope is what says it is checked.

This is the same defect the already-fixed `GetTheme` issue ("The theme record's sibling censuses in src/state.rs name fewer siblings than the store actually has") was filed for, on the one per-kind family the suite that fix produced does not see. It is distinct from the open `DeleteComponent` maintainability issue about the remove-and-release routine being written out once per kind: that one is about the code, this one is about the two censuses over it and the suite that claims to span every such family.

## Evidence

The three members of the family, in `services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs`.

state.rs:941-943 (no census, the member the others point at):
```rust
    /// Remove the component `id` names, and forget every client token that named
    /// it so the token map cannot outlive the record.
    pub fn remove_component(
```

state.rs:1110-1113 — names only `remove_component`, omitting `remove_theme`:
```rust
    /// Remove the form `id` names from the app environment the request addressed,
    /// and forget every client token that named it so the token map cannot outlive
    /// the record (the same bookkeeping [`Self::remove_component`] does).
    pub fn remove_form(
```

state.rs:1316-1320 — names only `remove_component`, omitting `remove_form`:
```rust
    /// Remove the theme `id` names, and forget every client token that named it
    /// so the token map cannot outlive the record — the same way
    /// [`ComAmazonawsAmplifyuibuilderAmplifyuibuilderState::remove_component`]
    /// releases a component.
    pub fn remove_theme(
```

The same file states the family has three members — `ClientTokens`' own doc, state.rs:366-375: "a `clientToken` names the record it created ... and the mapping is forgotten when the record is removed ([`Self::release`]), so a token map cannot outlive the records its entries name — the condition [`COMPONENT_QUOTA`], [`FORM_QUOTA`] and [`THEME_QUOTA`] bound the store under, one quota per deletable kind", and `ClientTokens::release` at state.rs:415-418: "Every remove of every kind releases its tokens through here."

The suite that forbids a short census, `tests/all/sibling_census_completeness.rs:5-16`:
```rust
//! The RULE under test: where a doc comment over one member of a per-kind family states
//! that member's COUNTERPARTS — or states that the convention a field follows is the one
//! the sibling kinds follow — it names EVERY other member of the family the file defines,
//! derived from the code rather than written out in prose. A census that is definite and
//! short by a member is what lets a later edit change some copies of one rule and leave
//! the rest behind, because the doc says the rest do not exist.
//!
//! The rows span what the rule generalises over: every per-kind family of this store is
//! derived from the file (the miss classifiers, the name lookups and the mutable lookups,
//! each found by the shape of its method names), ...
```
and the hand-typed list those rows actually come from, `tests/all/sibling_census_completeness.rs:69-88`:
```rust
const FAMILIES: [Family; 3] = [
    Family { about: "the miss classifiers", prefix: "classify_", suffix: "_miss", ... },
    Family { about: "the name lookups", prefix: "", suffix: "_named", ... },
    Family { about: "the mutable lookups", prefix: "", suffix: "_mut", ... },
];
```
with the census check keyed on one word, `tests/all/sibling_census_completeness.rs:40-42` and `:225-248`:
```rust
const COUNTERPART_MARKER: &str = "counterpart";
...
    for family in &FAMILIES {
        let members = members_of(family, &items, &kinds);
...
            if !member.doc.contains(COUNTERPART_MARKER) {
```
Neither remove doc contains "counterpart" and `remove_` is in no `Family`, so `every_stated_counterpart_census_names_the_whole_family` never looks at them.

For contrast, every family the suite DOES cover states its censuses in full: state.rs:1100-1107 (`classify_form_miss`: "The counterparts are [`Self::classify_component_miss`], [`Self::classify_theme_miss`] and [`Self::classify_codegen_job_miss`]") and state.rs:1349-1355 (`theme_named`: "the counterparts are [`Self::component_named`] and [`Self::form_named`]").

Test coverage of the CODE: `tests/all/form_delete.rs`, `tests/all/theme_deletion.rs` and `tests/all/client_token_bookkeeping.rs` drive the remove-and-release behaviour for all three kinds, so the code is exercised alike while the two docs state a smaller family and no suite checks them.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs at line 1110 and read remove_form's doc: the bookkeeping is stated as "the same bookkeeping [`Self::remove_component`] does" — naming one sibling.
2. Read remove_theme's doc at line 1316: "the same way [...::remove_component] releases a component" — again naming only the component member, not remove_form.
3. Confirm the family has three members: remove_component (state.rs:943), remove_form (state.rs:1113), remove_theme (state.rs:1320), and that ClientTokens::release (state.rs:415-418) says "Every remove of every kind releases its tokens through here."
4. Open tests/all/sibling_census_completeness.rs and read lines 5-16: the suite's rule is that such a census "names EVERY other member of the family the file defines", and its rows are claimed to span "every per-kind family of this store".
5. Read FAMILIES at lines 69-88: three hand-typed families, none of them `remove_<kind>`; and the check at lines 225-248, which only inspects docs containing COUNTERPART_MARKER ("counterpart"), which neither remove doc uses.
6. Conclude that the one per-kind family whose censuses are short is the one the completeness suite does not cover.
