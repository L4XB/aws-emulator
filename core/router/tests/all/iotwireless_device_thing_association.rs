// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the thing an AWS IoT Wireless device is associated with against the AWS IoT
//! control plane that owns the thing record, and every call it made was answered by one of
//! those two services — the pair the owning crate's own integration target now mounts on one
//! engine, exactly as `core/router/src/lib.rs` mounts them. The suite now lives there, as
//! `services/service-com-amazonaws-iotwireless-iotwireless/tests/all/iot_registry_device_thing_association.rs`,
//! with every row, assertion and the two-service harness unchanged; nothing of it was
//! dropped, and the gateway end that shared that harness moved beside it as
//! `iot_registry_gateway_thing_exclusivity.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
