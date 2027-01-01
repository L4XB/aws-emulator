// SPDX-License-Identifier: CC0-1.0

//! MERGED — this file is intentionally empty. It carries no test; it stays only because
//! `automod` declares one module per file under `tests/all/`, and an empty module compiles to
//! nothing.
//!
//! It held one of several suites that each asserted the same thing about a continuation token a
//! listing of this service cannot place a position for. They are now ONE table-driven suite,
//! `tests/all/unresumable_page_token.rs`, which spans every case they held between them — both
//! listings that serve such a token, every form the value takes, the page sizes, the selections
//! the alarm listing is asked for (including a composite alarm's children and each alarm type),
//! that a walk offered such a value stops having delivered each item once, and that the reads
//! whose own model words the refusal still refuse it. What an EMPTY or absent member asks for —
//! the first page — is held there too.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; the next change to touch this directory should delete it.
