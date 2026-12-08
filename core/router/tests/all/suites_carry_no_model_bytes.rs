// SPDX-License-Identifier: CC0-1.0

//! No suite of THIS test target carries a Smithy model's bytes into the binary.
//!
//! RULE under test: **a suite of the one test target that links every service crate of this
//! workspace reads a shipped Smithy model from the source tree at run time rather than
//! including it, so none of that model's bytes are linked into this binary's read-only
//! data.** A published AWS model is mostly text nothing serving a request consults — the
//! documentation written for a human reader of the API, its examples, and the endpoint and
//! smoke test cases a code generator is given — and an `include_str!`/`include_bytes!` of one
//! puts every byte of it into this target's read-only data, which the service crates'
//! embedded models, their code and 2,900 suites already share with a linker's own ±2 GiB
//! ceiling for a small-code-model binary. The crate that embeds a model for a SERVED request
//! states the same rule for a service crate's own binary, and carries its copy compressed
//! (`smithy_model_embed`); a suite needs no copy at all, because the file is in the checkout
//! it is already reading its expectations out of.
//!
//! The rows are every suite file of this target — one per file in `tests/all/`, at any depth,
//! whatever service it drives and whichever of the two include macros it might spell — so a
//! suite that starts embedding a model is a failing case wherever it lands and whatever it is
//! about. The reader is exercised on written-out sources below, including an include of a file
//! that is NOT a model (which stays allowed) and the run-time read this rule asks for.
//!
//! It reads files only; it starts no router and reaches no network.

use std::path::{Path, PathBuf};

/// The two macros that put a file's bytes into the binary at compile time.
const INCLUDE_MACROS: [&str; 2] = ["include_str!", "include_bytes!"];

/// Where a Smithy model sits inside the crate that ships it: an include whose path names this
/// directory carries that model's bytes into the binary.
const MODEL_DIRECTORY: &str = "smithy-model/";

/// This crate's `tests/all/` directory, which holds every suite of the `all` target.
fn suites_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("all")
}

/// Every `.rs` file beneath `dir`, at any depth, sorted by path: the files `automod` compiles
/// into this target, which is the set the rule is read for.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut held = Vec::new();
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("read an entry of {}: {error}", dir.display()))
            .path();
        if path.is_dir() {
            held.extend(rust_files(&path));
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            held.push(path);
        }
    }
    held.sort();
    held
}

/// Each include invocation in `source` whose path names a shipped Smithy model, as the text
/// between the macro's name and the end of the item holding it — which is where the included
/// path is written.
fn model_includes(source: &str) -> Vec<&str> {
    let mut held = Vec::new();
    for macro_name in INCLUDE_MACROS {
        for (at, _) in source.match_indices(macro_name) {
            let rest = &source[at + macro_name.len()..];
            let include = &rest[..rest.find(';').unwrap_or(rest.len())];
            if include.contains(MODEL_DIRECTORY) {
                held.push(include);
            }
        }
    }
    held
}

#[test]
fn no_suite_of_this_target_includes_a_shipped_smithy_model() {
    let suites = rust_files(&suites_dir());
    assert!(
        suites.len() > 100,
        "expected the suites of this target, read {} file(s)",
        suites.len()
    );
    // This file's own written-out cases below spell both macros over a model path, as the
    // sources a reader has to report; they are case material rather than an embed, so the
    // file states which one it is through `file!()` rather than by a name written twice.
    let own = Path::new(file!())
        .file_name()
        .expect("this file's path names a file")
        .to_string_lossy()
        .to_string();

    let mut reports = Vec::new();
    let mut read = 0usize;
    for suite in &suites {
        let name = suite
            .file_name()
            .expect("a walked file has a name")
            .to_string_lossy()
            .to_string();
        if name == own {
            continue;
        }
        read += 1;
        let source = std::fs::read_to_string(suite)
            .unwrap_or_else(|error| panic!("read {}: {error}", suite.display()));
        for include in model_includes(&source) {
            reports.push(format!(
                "case {name:?}: expected the model to be read from the source tree at run \
                 time, got an include of it: {include:?}"
            ));
        }
    }
    assert!(
        reports.is_empty(),
        "expected none of the {read} suites of this target to carry a model's bytes into the \
         binary, got {} that do: {reports:#?}",
        reports.len()
    );
}

#[test]
fn the_reader_reports_an_include_of_a_model_and_leaves_the_other_reads_alone() {
    // One written-out source per way a suite can reach a model or another file, with how many
    // reports each owes: only an include whose path names a shipped model carries its bytes.
    let cases: [(&str, &str, usize); 6] = [
        (
            "a run-time read of a model from the source tree",
            "let text = std::fs::read_to_string(concat!(env!(\"CARGO_MANIFEST_DIR\"), \
             \"/../../services/service-x/smithy-model/x.json\")).unwrap();",
            0,
        ),
        (
            "an include of a model as text",
            "const MODEL: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \
             \"/../../services/service-x/smithy-model/x.json\"));",
            1,
        ),
        (
            "an include of a model as bytes",
            "static MODEL: &[u8] = include_bytes!(\"../../services/service-x/smithy-model/\
             x.json\");",
            1,
        ),
        (
            "an include of a model overlay beside it",
            "const OVERLAY: &str = include_str!(\"../../services/service-x/smithy-model/\
             local-additions.json\");",
            1,
        ),
        (
            "an include of a file that is not a model",
            "const FIXTURE: &str = include_str!(\"../data/certificate_authority_a.pem\");",
            0,
        ),
        (
            "both macros over a model in one file",
            "const MODEL: &str = include_str!(\"../../services/service-x/smithy-model/x.json\");\n\
             static RAW: &[u8] = include_bytes!(\"../../services/service-x/smithy-model/x.json\");",
            2,
        ),
    ];
    for (case, source, expected) in cases {
        let found = model_includes(source);
        assert_eq!(
            found.len(),
            expected,
            "case {case:?}: expected {expected} report(s), got {found:#?}"
        );
    }
}
