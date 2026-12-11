// SPDX-License-Identifier: CC0-1.0

//! Every suite file a crate holds is DECLARED, so the crate's `all` target compiles it.
//!
//! A file under `tests/all/` that no root declares is compiled nowhere: its tests never run,
//! and nothing reports that they do not. For a crate whose root is a `tests/all.rs` list, the
//! declaration is a line in that file; for a crate rooted at `tests/all/main.rs`, `automod`
//! declares one module per file beside it, so the rule holds by construction and there is
//! nothing to read.
//!
//! This target is the one that links every service crate, so it is where the rule is read for
//! all of them. It reads files only; it starts no router and reaches no network.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::all_rs_declares_each_suite_once::{
    declaration_roots, declared_suite_files, workspace_root,
};

/// Every `.rs` file directly under the `all/` directory beside the declaration root `root`,
/// which are the files that root has to declare.
///
/// A file in a SUBDIRECTORY of `all/` is declared by the suite that owns it (the layout's own
/// escape hatch for a suite's child modules), not by the root, so only the top level is read.
fn suite_files_beside(root: &Path) -> Vec<PathBuf> {
    let directory = root
        .parent()
        .expect("a tests/all.rs has a tests/ parent")
        .join("all");
    let Ok(entries) = fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|kind| kind == "rs"))
        .collect();
    files.sort();
    files
}

#[test]
fn every_suite_file_beside_a_declaration_root_is_declared_by_it() {
    let root = workspace_root();
    let roots = declaration_roots();
    assert!(
        roots.len() > 100,
        "expected one declaration root per service crate under {}, read {} of them",
        root.display(),
        roots.len()
    );

    let mut reports = Vec::new();
    for declaration_root in &roots {
        let declared: BTreeSet<PathBuf> = declared_suite_files(declaration_root)
            .into_iter()
            .collect();
        for file in suite_files_beside(declaration_root) {
            // The root itself is not a suite of the directory beside it, and a crate that
            // keeps BOTH layouts is reported by the sibling that reads the roots.
            if declared.contains(&file) {
                continue;
            }
            let case = file.strip_prefix(&root).unwrap_or(&file).display().to_string();
            reports.push(format!(
                "case {case}: expected the declaration root {} to declare this suite file, \
                 got no declaration naming it, so its tests are compiled nowhere",
                declaration_root
                    .strip_prefix(&root)
                    .unwrap_or(declaration_root)
                    .display()
            ));
        }
    }

    assert!(
        reports.is_empty(),
        "expected every suite file beside the {} declaration roots to be declared, got {} \
         that are not: {reports:#?}",
        roots.len(),
        reports.len()
    );
}
