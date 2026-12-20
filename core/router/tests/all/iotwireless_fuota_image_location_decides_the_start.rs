// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove which location a FUOTA start's refusal names, which documents decide the firmware
//! image's read and what an unanswerable question leaves the start at, and every call it made
//! was answered by AWS IoT Wireless, Amazon S3 or IAM — the three the owning crate's own
//! integration target now mounts on one engine, exactly as `core/router/src/lib.rs` mounts
//! them. The suite now lives there, as
//! `services/service-com-amazonaws-iotwireless-iotwireless/tests/all/fuota_image_location_decides_the_start.rs`,
//! with every row and assertion unchanged; the wire helpers it imported from this directory
//! moved with it, the form encoder as the maintained crate this workspace already uses.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
