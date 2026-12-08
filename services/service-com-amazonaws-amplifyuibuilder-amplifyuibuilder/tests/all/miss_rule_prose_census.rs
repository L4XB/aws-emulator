// SPDX-License-Identifier: CC0-1.0

//! The census of this crate's prose statements of the wrong-scope-vs-absent miss rule,
//! DERIVED from the crate's own files.
//!
//! The rule a call addressed by the identifier triple (appId, environmentName, id) follows
//! for an id it cannot resolve is written down twice over — as code in the handlers, and as
//! prose in the module doc of every file that states which of the two classes such an id
//! falls in. The suites that hold that prose to the wire read their census from here, and
//! WHICH suites those are is derived too — the case below reads them off the code that takes
//! this module's readings, and holds each one to reading the census rather than naming the
//! files it covers: [`super::read_and_delete_scope_classes`]
//! pairs each class with the status its own run observed, [`super::theme_scope_classes`]
//! holds every copy to naming both classes of the pair, and
//! [`super::classifying_handlers_state_the_miss_rule`] holds every handler that classifies a
//! miss to standing in the census at all.
//!
//! The readings those suites share live here as well, so one rule is not held by two copies
//! of the code that reads it: [`paired_status`], which is the status a PARAGRAPH pairs a
//! class with, and [`assert_states_the_rule_answered`], which holds one file's statement to
//! the statuses a run observed.
//!
//! The RULE under test: a census that claims to hold EVERY prose copy of a rule has to be
//! DERIVED from the crate's files by a stated, mechanical criterion. A hand-kept list of
//! `include_str!` entries cannot hold that claim up — a file that states the rule and is
//! left out of the list is held to nothing, and nothing fails — and two hand-kept lists of
//! one rule disagree about which files state it. [`super::kind_table_citation`] applies the
//! same rule to the case table of [`super::codegen_job_scope`]: the completeness of a list
//! is the half worth deriving.
//!
//! The criterion, which is what makes the claim checkable: a file states this rule when the
//! SUMMARY of its module doc — the `//!` block at the top of the file, down to the first
//! `//!` heading, which in a handler is where the generated contract of the modelled
//! operation begins — states membership of BOTH classes of the pair by WHERE the id
//! resolves, in the phrasings [`MissClass::predicates`] lists. A file that states one class
//! alone, or that tells the classes apart by the scope the request addressed (which the ids
//! of both classes fail to name a resource in), states no copy of this rule and is not
//! censused.

use std::path::Path;

/// One of the two classes an id the service cannot resolve falls in, with the prose this
/// crate's rule is stated in: the shape the class is reported as, and the predicate that
/// decides membership of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MissClass {
    WrongScope,
    Absent,
}

impl MissClass {
    pub(crate) const ALL: [Self; 2] = [Self::WrongScope, Self::Absent];

    /// The modelled shape the class is reported as.
    pub(crate) fn shape(self) -> &'static str {
        match self {
            Self::WrongScope => "InvalidParameterException",
            Self::Absent => "ResourceNotFoundException",
        }
    }

    /// The phrasings this crate's prose states membership of the class with — all of them
    /// about WHERE the id resolves, which is what decides the class. A statement that
    /// gives none of them describes the class by the scope the request addressed, which
    /// the ids of BOTH classes fail to name a resource in, so it tells its reader that one
    /// refusal answers every unresolvable id.
    pub(crate) fn predicates(self) -> &'static [&'static str] {
        match self {
            Self::WrongScope => &[
                "another app environment",
                "different app environment",
                "another app or environment",
            ],
            Self::Absent => &["anywhere", "nowhere"],
        }
    }
}

/// The directory this crate's handlers live in, which is where a handler that classifies a
/// miss in CODE is looked for.
pub(crate) const HANDLER_DIRECTORY: &str = "src/ops";

/// The directories of this crate a prose copy of the rule lives in: the handler of an
/// operation, and the suite that drives one. Both are read from disk when the test runs, so
/// a file that states the rule is censused without anyone listing it.
const CENSUSED_DIRECTORIES: [&str; 2] = [HANDLER_DIRECTORY, "tests/all"];

/// Every `.rs` file of one directory of this crate: its path from the crate root, and its
/// source.
pub(crate) fn rust_sources_under(directory: &str) -> Vec<(String, String)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
    let entries =
        std::fs::read_dir(&path).unwrap_or_else(|error| panic!("reading {directory}: {error}"));
    let mut sources: Vec<(String, String)> = Vec::new();
    for entry in entries {
        let file = entry
            .unwrap_or_else(|error| panic!("an entry of {directory}: {error}"))
            .path();
        if file.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let source = std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("reading {directory}/{name}: {error}"));
        sources.push((format!("{directory}/{name}"), source));
    }
    assert!(
        !sources.is_empty(),
        "case {directory:?}: this crate's {directory} directory must hold the files the \
         census is derived from, found none"
    );
    sources.sort();
    sources
}

/// The SUMMARY of a file's module doc as its PARAGRAPHS: the `//!` block at the top of the
/// file, down to the first `//!` heading, each run of doc lines between blank doc lines
/// joined into one string.
///
/// The summary is the first prose a reader and an editor of the file meet, and so the one
/// place a rule can be stated as something the service does not do. The paragraph is the
/// unit a statement is made in: a class and a status written in one paragraph are a pairing
/// the prose states, two written in different paragraphs are not. The block ENDS at the
/// first line of code, so a `//!` line quoted inside a string literal further down the file
/// is code and not prose.
pub(crate) fn module_doc_paragraphs(source: &str) -> Vec<String> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut open = String::new();
    let mut in_block = false;
    for line in source.lines().map(str::trim_start) {
        let Some(text) = line.strip_prefix("//!") else {
            // Before the block: the license header and the blank line under it. After it:
            // the code, which the module doc does not reach into.
            if in_block {
                break;
            }
            continue;
        };
        in_block = true;
        let text = text.trim();
        if text.starts_with("##") {
            break;
        }
        if text.is_empty() {
            if !open.is_empty() {
                paragraphs.push(std::mem::take(&mut open));
            }
            continue;
        }
        if !open.is_empty() {
            open.push(' ');
        }
        open.push_str(text);
    }
    if !open.is_empty() {
        paragraphs.push(open);
    }
    paragraphs
}

/// The whole summary of a file's module doc, as one string.
pub(crate) fn module_doc_summary(source: &str) -> String {
    module_doc_paragraphs(source).join(" ")
}

/// Whether a module-doc summary STATES this rule: it states membership of both classes of
/// the pair by where the id resolves. This is the census's criterion, and the one thing the
/// list of prose copies is derived by.
pub(crate) fn states_the_miss_rule(summary: &str) -> bool {
    let lowercase = summary.to_lowercase();
    MissClass::ALL.iter().all(|class| {
        class
            .predicates()
            .iter()
            .any(|predicate| lowercase.contains(predicate))
    })
}

/// Every prose copy of the miss rule in this crate: the file it lives in, and that file's
/// source, derived by the criterion above over every handler and every suite.
pub(crate) fn prose_copies() -> Vec<(String, String)> {
    let mut copies: Vec<(String, String)> = CENSUSED_DIRECTORIES
        .iter()
        .flat_map(|directory| rust_sources_under(directory))
        .filter(|(_, source)| states_the_miss_rule(&module_doc_summary(source)))
        .collect();
    copies.sort();
    assert!(
        !copies.is_empty(),
        "the crate states this rule in its handlers and its suites, so the census must hold \
         copies of it, derived none"
    );
    copies
}

/// The prose copies the two censuses this module replaced listed BETWEEN them, as a
/// regression floor: a derivation that loses one of these holds less prose than the lists
/// did. The last two were listed by the theme census and omitted by the read-and-delete
/// one, which is the omission this module exists to make impossible.
const FORMERLY_LISTED: [&str; 16] = [
    "src/ops/get_component.rs",
    "src/ops/update_component.rs",
    "src/ops/delete_component.rs",
    "src/ops/get_form.rs",
    "src/ops/update_form.rs",
    "src/ops/delete_form.rs",
    "src/ops/get_theme.rs",
    "src/ops/update_theme.rs",
    "src/ops/delete_theme.rs",
    "tests/all/form_delete.rs",
    "tests/all/read_and_delete_scope_classes.rs",
    "tests/all/theme_deletion.rs",
    "tests/all/theme_update.rs",
    "tests/all/update_absent_id_refusal_class.rs",
    "tests/all/component_refusals.rs",
    "tests/all/theme_scope_classes.rs",
];

/// The derived census holds every prose copy the hand-kept lists held, and both halves of
/// the claim — handlers and suites — are in it.
#[test]
fn the_census_holds_every_prose_copy_the_hand_kept_lists_held() {
    let copies = prose_copies();
    let censused: Vec<&str> = copies.iter().map(|(path, _)| path.as_str()).collect();

    for path in FORMERLY_LISTED {
        assert!(
            censused.contains(&path),
            "case {path:?}: this file's module doc states the miss rule, so the derived \
             census must hold it, got {censused:?}"
        );
    }

    for directory in CENSUSED_DIRECTORIES {
        let held = censused
            .iter()
            .filter(|path| path.starts_with(directory))
            .count();
        assert!(
            held > 0,
            "case {directory:?}: this rule is stated in both the handlers and the suites, so \
             the census must hold copies from {directory}, got {censused:?}"
        );
    }
}

/// The criterion counts a statement of the PAIR and nothing else. The rows differ along
/// what it generalises over: which class a doc states, the phrasing it states membership
/// with, whether it tells the classes apart by where the id resolves or by the scope the
/// request addressed, and whether the statement stands in the summary at all.
#[test]
fn the_criterion_counts_a_statement_of_the_pair_and_nothing_else() {
    let rows: [(&str, bool, &str); 8] = [
        (
            "the pair, stated by where the id resolves",
            true,
            "//! An id another app environment owns is a wrong-scope request\n\
             //! (`InvalidParameterException`, HTTP 400); an id that resolves nowhere is\n\
             //! absent (`ResourceNotFoundException`, HTTP 404).\n",
        ),
        (
            "the pair, in this crate's other phrasings",
            true,
            "//! An id a different app environment owns answers HTTP 400, and an id that\n\
             //! names no resource anywhere answers HTTP 404.\n",
        ),
        (
            "the wrong-scope class alone",
            false,
            "//! An id another app environment owns is refused with HTTP 400 and this\n\
             //! service's one wrong-scope sentence.\n",
        ),
        (
            "the absent class alone",
            false,
            "//! An id that names no resource anywhere answers HTTP 404 with this service's\n\
             //! one not-found literal.\n",
        ),
        (
            "both refusals, told apart by the scope the request addressed",
            false,
            "//! An id that names no resource in the app environment addressed is refused:\n\
             //! HTTP 400 when the request is malformed and HTTP 404 when it is not.\n",
        ),
        (
            "the pair, stated below a heading instead of in the summary",
            false,
            "//! This operation reports the stored record.\n\
             //!\n\
             //! ## Errors\n\
             //!\n\
             //! An id another app environment owns answers HTTP 400; an id that resolves\n\
             //! nowhere answers HTTP 404.\n",
        ),
        ("no module doc at all", false, "fn main() {}\n"),
        (
            "a doc line quoted in the code below the module doc",
            false,
            concat!(
                "//! This operation reports the stored record.\n",
                "\n",
                "const EXAMPLE: &str = \"//! an id another app environment owns\n",
                "//! and an id that resolves nowhere\";\n",
            ),
        ),
    ];

    for (case, expected, source) in rows {
        let summary = module_doc_summary(source);
        let states = states_the_miss_rule(&summary);
        assert_eq!(
            states, expected,
            "case {case:?}: expected the criterion to count this doc as a statement of the \
             pair = {expected}, got {states} for {summary:?}"
        );
    }
}

/// A file's CODE: its lines with every comment and doc line dropped, so prose that NAMES a
/// construct is never read as code that uses it.
pub(crate) fn code_of(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<&str>>()
        .join("\n")
}

/// The call a suite reads this census by: what a suite that holds this crate's prose to the
/// wire must do instead of keeping a list of the files it holds.
const CENSUS_CALL: &str = "prose_copies(";

/// What marks a file as a suite that holds this prose to the wire: its code TAKES this
/// module's readings, which is the one thing such a suite cannot do without. It is
/// independent of [`CENSUS_CALL`] — a suite that reads the paragraphs and the classes from
/// here and then names the files it holds itself satisfies this and fails the case below,
/// which is the drift the case exists to catch.
const CENSUS_IMPORT: &str = "miss_rule_prose_census::";

/// This module's own file, which the derivation below leaves out: it DERIVES the census
/// rather than holding prose to the wire, and it is where the markers of both halves of the
/// rule — the import above and the embedded-source call the case forbids — are written as the
/// very strings they stand for.
const CENSUS_MODULE: &str = "tests/all/miss_rule_prose_census.rs";

/// The suites of this crate that hold this prose to the wire: the files whose CODE takes this
/// module's readings, derived from `tests/all` rather than listed.
fn census_reading_suites() -> Vec<String> {
    let suites: Vec<String> = rust_sources_under("tests/all")
        .into_iter()
        .filter(|(path, source)| path != CENSUS_MODULE && code_of(source).contains(CENSUS_IMPORT))
        .map(|(path, _)| path)
        .collect();
    assert!(
        suites.len() >= 2,
        "this crate holds its prose statements of the miss rule to the wire in several \
         suites, so the derivation must find them, got {suites:?}"
    );
    suites
}

/// No suite that holds this crate's prose to the wire keeps a list of the files it holds:
/// each reads the derived census, so two censuses of one rule cannot disagree about which
/// files state it — and WHICH suites those are is derived here too, by the readings they take
/// from this module, so a suite added later is held to the same rule without being listed.
#[test]
fn every_suite_that_holds_this_prose_reads_the_derived_census() {
    let sources = rust_sources_under("tests/all");

    for path in census_reading_suites() {
        let (_, source) = sources
            .iter()
            .find(|(censused, _)| *censused == path)
            .unwrap_or_else(|| panic!("case {path:?}: this crate must hold the suite"));
        let code = code_of(source);
        assert!(
            code.contains(CENSUS_CALL),
            "case {path:?}: a suite that takes this module's readings must hold the DERIVED \
             census to its rule rather than name the files it holds, got code calling no \
             census derivation"
        );
        assert!(
            !code.contains("include_str!"),
            "case {path:?}: a census of this rule listed file by file omits a file that \
             states it and fails nothing, so the suite must embed no source of its own, got \
             code that does"
        );
    }
}

/// Every character offset at which `paragraph` writes `status` as an HTTP status — the
/// spellings this crate's prose uses, `HTTP 404`, `(404)` and a bare `404` in a table cell —
/// and never the digits of a longer number that merely contains them.
fn status_offsets(paragraph: &str, status: u16) -> Vec<usize> {
    let digits = status.to_string();
    let bytes = paragraph.as_bytes();
    paragraph
        .match_indices(&digits)
        .filter(|(at, _)| {
            let before = at.checked_sub(1).and_then(|index| bytes.get(index)).copied();
            let after = bytes.get(at + digits.len()).copied();
            !before.is_some_and(|byte| byte.is_ascii_digit())
                && !after.is_some_and(|byte| byte.is_ascii_digit())
        })
        .map(|(at, _)| at)
        .collect()
}

/// The status the PARAGRAPH naming a class writes nearest to it, at `offset` — the status
/// that statement pairs the class with. The paragraph is the unit a pairing is stated in: a
/// class named in one paragraph and a status written in another are two statements, not one
/// pairing.
///
/// `None` when the paragraph writes neither status (a paragraph that names the classes by
/// shape alone pairs them with no status, and so contradicts none) or writes two of them
/// equally near, which pairs the class with neither.
pub(crate) fn paired_status(paragraph: &str, offset: usize, statuses: [u16; 2]) -> Option<u16> {
    let mut distances: Vec<(usize, u16)> = statuses
        .iter()
        .flat_map(|status| {
            status_offsets(paragraph, *status)
                .into_iter()
                .map(move |at| (at.abs_diff(offset), *status))
        })
        .collect();
    distances.sort_unstable();
    let (nearest, status) = *distances.first()?;
    if distances
        .iter()
        .any(|(distance, other)| *distance == nearest && *other != status)
    {
        return None;
    }
    Some(status)
}

/// Hold ONE file's stated rule to the two answers a run observed: it names both classes of
/// the pair, states each one's membership by WHERE the id resolves, and pairs each — in the
/// paragraph that names it — with the status that class was answered with. A statement that
/// names one class, or that describes a class by the scope the request addressed (which the
/// ids of both classes fail to name a resource in), or that pairs a class with the other's
/// status, is a contract no caller gets.
///
/// The reading every suite that holds this prose to the wire makes, so the statuses a run
/// observed are compared with the prose in one place rather than in a copy per suite.
pub(crate) fn assert_states_the_rule_answered(
    path: &str,
    source: &str,
    answered: [(MissClass, u16); 2],
) {
    let paragraphs = module_doc_paragraphs(source);
    let summary = paragraphs.join(" ");
    assert!(
        !summary.is_empty(),
        "case {path:?}: expected a module doc stating what the operation answers for an id it \
         cannot resolve, found none"
    );
    let lowercase = summary.to_lowercase();
    let statuses = answered.map(|(_, status)| status);

    for (class, status) in answered {
        assert!(
            summary.contains(class.shape()),
            "case {path:?}: the stated rule must name the {class:?} class ({}, the status \
             {status} answers it), got {summary:?}",
            class.shape()
        );
        assert!(
            class
                .predicates()
                .iter()
                .any(|predicate| lowercase.contains(predicate)),
            "case {path:?}: the stated rule must say which ids fall in the {class:?} class by \
             where the id resolves (one of {:?}), not by the scope the request addressed, got \
             {summary:?}",
            class.predicates()
        );

        for paragraph in &paragraphs {
            for (at, _) in paragraph.match_indices(class.shape()) {
                let Some(paired) = paired_status(paragraph, at, statuses) else {
                    continue;
                };
                assert_eq!(
                    paired, status,
                    "case {path:?}: the stated rule pairs the {class:?} class ({}) with HTTP \
                     {paired}, but the emulator answers HTTP {status} for it, got {paragraph:?}",
                    class.shape()
                );
            }
        }
    }
}
