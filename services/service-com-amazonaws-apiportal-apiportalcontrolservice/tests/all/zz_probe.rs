// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite file, carrying no test.
//!
//! It is here only because the fixer tool set that wrote it can write a file but not remove
//! one: it held a scratch probe that read back the wording this crate's refusals carry while
//! `collection_clause_values.rs` and `element_constraint_clauses.rs` beside it were being
//! written, and both of those now assert that wording as tables. `automod` declares this as an
//! empty module, which compiles to nothing and runs no test; the next change to touch this
//! directory should delete the file.
