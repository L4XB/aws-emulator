Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: 634a224719043ec43648a8577816a559af6ff25d

# The miss-rule prose census omits codegen_job_scope.rs — the suite the crate says OWNS that rule — whose doc states both classes only as bare statuses in a table the census cannot read

_Filed: 2026-12-07T12:24:27Z_
_Operation: GetForm | Class: error-response_

> _Note: this issue was identified against the code base at commit `634a224719043ec43648a8577816a559af6ff25d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/theme_scope_classes.rs` holds `STATED_COPIES`, a hand-maintained constant whose own doc declares it to be EVERY prose copy of the wrong-scope-vs-absent miss rule in this crate, with an explicit listing criterion: a file is listed when its MODULE doc states what an operation addressed by (appId, environmentName, id) answers for an id it cannot resolve. The test `every_stated_copy_of_the_miss_rule_names_both_classes` then holds each listed copy to naming both classes, and to giving the other class's status whenever it gives one.

`tests/all/codegen_job_scope.rs` meets that criterion as plainly as any file in the crate: its module doc is entirely about that rule, names all four triple-addressed resources, and tabulates both classes with both statuses and both messages. The crate also says in so many words that this is the suite that OWNS the rule (`kind_table_citation.rs:20-22`: "`codegen_job_scope` owns the classification's own rules (which failure falls in which class)"). It is not in `STATED_COPIES`, and the sibling census in `read_and_delete_scope_classes.rs` derives its paths as `src/ops/{operation}_{stem}.rs`, so it cannot reach a test file either. The owner of the rule is in neither census of the rule.

The omission is load-bearing rather than cosmetic. `codegen_job_scope.rs` states the two statuses only as bare table cells (`| 400    |`, `| 404    |`) and names neither exception shape, while the census's reader recognises a status only as `HTTP 400` or `(400)` (`names_status`, theme_scope_classes.rs:644-646) and a class only by that status or by the shape name (`names_class`, 651-653). Adding the file to `STATED_COPIES` as it is spelled today therefore FAILS the test — which is exactly the signal the census exists to raise, and which the omission suppresses. As it stands, the prose copy that the crate designates as the rule's owner is held to nothing: were its table to drop the 400 row and leave one refusal for every unresolvable id, no test in this crate would notice.

## Evidence

The census and its completeness claim plus listing criterion — services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/tests/all/theme_scope_classes.rs:557-565:

    /// Every prose copy of the miss rule in this crate: the file it lives in, and that file's
    /// source.
    ///
    /// A file is listed when its MODULE doc — the first prose a reader and an editor of the
    /// file meet — states what an operation addressed by (appId, environmentName, id) answers
    /// for an id it cannot resolve. A module doc that states another rule and leaves the
    /// refusal classes to the doc of the case that drives them (`form_update.rs`,
    /// `theme_lifecycle.rs`) states no copy of this rule and is not listed.
    const STATED_COPIES: [(&str, &str); 16] = [

Its seven test-suite entries (theme_scope_classes.rs:565-587) are `theme_update.rs`, `theme_deletion.rs`, `theme_scope_classes.rs`, `read_and_delete_scope_classes.rs`, `update_absent_id_refusal_class.rs`, `form_delete.rs`, `component_refusals.rs`; its nine `src/ops` entries (588-623) are get/update/delete for theme, form and component. `codegen_job_scope.rs` appears nowhere.

The omitted prose copy, which states the rule for every triple-addressed resource — tests/all/codegen_job_scope.rs:3-15:

    //! Addressing one of this service's resources in the WRONG SCOPE, end to end over HTTP.
    //!
    //! Every resource of this service that is addressed by (appId, environmentName, id) —
    //! `CodegenJobResource`, `FormResource`, `ComponentResource` and `ThemeResource` all carry
    //! that same identifier triple
    //! ...
    //! — tells TWO failures apart by WHERE the id resolves, and the classification is per
    //! failure class, not per resource kind:
    //!
    //! | the id ...                                 | status | message                                              |
    //! |--------------------------------------------|--------|------------------------------------------------------|
    //! | resolves under another app environment     | 400    | contains "does not belong to that app or environment"|
    //! | resolves nowhere                           | 404    | "The item specified was not found"                   |

That this is the file the crate designates as the rule's owner — tests/all/kind_table_citation.rs:20-22:

    //! `codegen_job_scope` owns the classification's own rules (which failure falls in which
    //! class) and the request harness this suite drives; this suite is about the table those
    //! rules are run over.

Why the omission is load-bearing: the census's reader accepts a status only in two spellings, neither of which the table above uses, and the shape names are absent from that doc — tests/all/theme_scope_classes.rs:641-653:

    /// True when `summary` gives `status` as an HTTP status — the two spellings this crate's
    /// prose uses, `HTTP 404` and `(404)` — so a length bound or a count that happens to be
    /// three digits is not read as one.
    fn names_status(summary: &str, status: u16) -> bool {
        summary.contains(&format!("HTTP {status}")) || summary.contains(&format!("({status})"))
    }
    ...
    fn names_class(summary: &str, shape: &str, status: u16) -> bool {
        summary.contains(shape) || names_status(summary, status)
    }

The check the omitted copy escapes — theme_scope_classes.rs:655-660:

    /// Every prose copy of the rule names BOTH classes of the pair. A copy that names one of
    /// them tells its reader that one refusal answers every unresolvable id, which is a rule
    /// neither this service nor any case of this crate follows.
    #[test]
    fn every_stated_copy_of_the_miss_rule_names_both_classes() {
        for (path, source) in STATED_COPIES {

The sibling census that also cannot reach a test file's statement for this kind — tests/all/read_and_delete_scope_classes.rs:612:

    let expected = format!("src/ops/{operation}_{}.rs", kind.stem());

Test coverage: `theme_scope_classes.rs::every_stated_copy_of_the_miss_rule_names_both_classes` (line 658) passes today only because `codegen_job_scope.rs` sits outside its list; the classification it states is the one `src/state.rs:1640-1656` (`classify_id_miss`) implements and `src/ops/get_form.rs:162-169`, `src/ops/get_codegen_job.rs:174-181` and their siblings answer.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/tests/all/theme_scope_classes.rs and read the doc of `STATED_COPIES` at lines 557-564: it claims to list every prose copy of the miss rule in this crate and states the criterion for being listed.
2. Read the 16 entries at lines 565-623: seven test suites and the get/update/delete handlers of component, form and theme. `tests/all/codegen_job_scope.rs` is absent.
3. Open tests/all/codegen_job_scope.rs and read its module doc (lines 3-20): it states, for every resource addressed by (appId, environmentName, id), both classes of the pair with both statuses and both messages — the listing criterion verbatim.
4. Read tests/all/kind_table_citation.rs:20-22: the crate itself says `codegen_job_scope` owns the classification's own rules, i.e. the omitted file is the rule's owner.
5. Read theme_scope_classes.rs:644-646 and 651-653: `names_status` accepts only `HTTP 400` / `(400)` and `names_class` only that or the shape name — none of which the omitted doc's table cells (`| 400    |`, `| 404    |`) match.
6. Add the file to `STATED_COPIES` and run `every_stated_copy_of_the_miss_rule_names_both_classes`: it fails, showing the omission is what keeps the suite green rather than the prose satisfying it.
7. Confirm read_and_delete_scope_classes.rs:612 builds its census paths as `src/ops/{operation}_{stem}.rs`, so the omitted statement is in neither census and is held to nothing.
