// SPDX-License-Identifier: CC0-1.0

//! Removed: the ECDH agreement this file held is now [`super::key_agreement`].
//!
//! Both were written for the same gap — an ECDH established PIN encryption key — and the
//! one that serves the store is the other file, which this module's callers
//! (`super::super::state::ecdh` in the data plane) now ask instead.
