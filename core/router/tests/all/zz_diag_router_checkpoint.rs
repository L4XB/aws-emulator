// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the CALL SHAPES the started-binary suites of this directory
//! drove the emulator through, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: one signed call to the emulator a customer STARTS — the built binary on its own
//! TLS port, carrying the `Host` of the emulator's own address and signed as an SDK signs it —
//! and the form-wire, `X-Amz-Target` and Amazon SQS calls built on it. Its callers were the
//! Elastic Beanstalk worker-tier leg on the started binary and the Auto Scaling checkpoint probe,
//! both now husks themselves (`crate::zz_diag_eb_worker_ready`,
//! `crate::zz_diag_started_checkpoint`), so nothing called these shapes any more.
//!
//! Who holds a started-binary call now: `crate::started_emulator`, which every suite that drives
//! the built binary reaches it through.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a helper nothing calls is reach spent on nothing, and the
//! workspace's `dead_code` lint refuses it besides.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one; the next change to touch this directory should delete it.
