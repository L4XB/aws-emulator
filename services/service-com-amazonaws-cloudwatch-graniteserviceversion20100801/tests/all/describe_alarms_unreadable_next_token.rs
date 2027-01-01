// SPDX-License-Identifier: CC0-1.0

//! MERGED — this file is intentionally empty. It carries no test; it stays only because
//! `automod` declares one module per file under `tests/all/`, and an empty module compiles to
//! nothing.
//!
//! It held one of several suites that each asserted the same thing about a continuation token a
//! listing of this service cannot place a position for. They are now ONE table-driven suite,
//! `tests/all/unresumable_page_token.rs`, whose selection rows cover the FILTERED selections of
//! the alarm listing (a name prefix, an exact name list, a state, each alarm type and a composite
//! alarm's children), beside the forms the value takes and the page sizes.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; the next change to touch this directory should delete it.
