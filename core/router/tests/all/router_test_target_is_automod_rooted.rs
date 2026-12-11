// SPDX-License-Identifier: CC0-1.0

//! This crate's one integration-test target is rooted at the `automod` root, and at no
//! hand-maintained list beside it.
//!
//! `tests/all/main.rs` holds `automod::dir!("tests/all")`, which declares one module per `.rs`
//! file in that directory: a suite is a new file and needs no declaration. A `tests/all.rs`
//! beside it would be a SECOND target named `all`, which cargo rejects, and the suites it
//! listed would be compiled twice or not at all — so the rule read here is that this crate
//! keeps the automod root and no list.
//!
//! It reads files only; it starts no router and reaches no network.

use crate::all_rs_declares_each_suite_once::{all_rs, tests_dir};

/// What the root has to invoke for the directory beside it to be declared.
const AUTOMOD_INVOCATION: &str = "automod::dir!(\"tests/all\")";

#[test]
fn the_router_test_target_is_rooted_at_its_automod_root() {
    let root = tests_dir().join("all").join("main.rs");
    let source = std::fs::read_to_string(&root)
        .unwrap_or_else(|error| panic!("read {}: {error}", root.display()));
    assert!(
        source.contains(AUTOMOD_INVOCATION),
        "expected {} to declare this target's suites with {AUTOMOD_INVOCATION}, got:\n{source}",
        root.display()
    );
    assert!(
        all_rs().is_none(),
        "expected no tests/all.rs beside {}: a second root named `all` is a second target, \
         and the suites it listed would not be the ones automod compiles",
        root.display()
    );
}
