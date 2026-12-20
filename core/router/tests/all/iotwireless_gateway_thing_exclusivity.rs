// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove which outcome an AWS IoT Wireless gateway's thing binding answers when the AWS
//! IoT registry and the holding gateway disagree, and every call it made was answered by one
//! of those two services — the pair the owning crate's own integration target now mounts on
//! one engine, exactly as `core/router/src/lib.rs` mounts them. The suite now lives there, as
//! `services/service-com-amazonaws-iotwireless-iotwireless/tests/all/iot_registry_gateway_thing_exclusivity.rs`,
//! with every row and assertion unchanged, sharing the same moved harness as the device end
//! it shared one here.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
