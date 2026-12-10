// SPDX-License-Identifier: CC0-1.0

//! Deliberately empty. What this file held — the rule that Amazon S3's two ADDRESS FORMS, the
//! path-style and the virtual-hosted-style, reach the same object across the one emulator —
//! needs ONE service, so it now lives beside the service that owns it, as
//! `services/service-com-amazonaws-s3-amazons3/tests/all/address_forms.rs`, where it asserts
//! exactly the same rule over the same rows. The one test target that links every service of
//! this workspace is at the linker's reach limit, and a suite needing a single service does not
//! belong in it. `automod` declares one module per `.rs` file beside this one, so this file is
//! still declared; it asserts nothing, on purpose.
