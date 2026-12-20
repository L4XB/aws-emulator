// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the setup an SES send-event-publication scenario performs when its events are
//! published through a Firehose stream into Amazon S3 — the bucket, the IAM roles, the stream
//! delivering to that bucket, and the SESv2 identity plus configuration set whose event
//! destination names the stream Firehose minted — over the seven services that setup needs
//! and no others.
//!
//! Those seven are mounted on one engine, and the same rows are driven over the same
//! in-process transport, in the crate that owns the surface they set up:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! firehose_event_destination_setup_across_services.rs`, whose test target links those crates
//! alone. The three peers that share SESv2's signing name moved with it, so the routing
//! resolution the rows pin — a request served by the ONE service whose endpoint and wire form
//! it addresses, never by the signing name alone — is still asserted against the collision it
//! is about.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the x86-64 link budget a
//! release is refused past: a suite a single service crate's target can run belongs in that
//! crate.
