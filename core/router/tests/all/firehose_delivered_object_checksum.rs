// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the delivery it
//! drove.
//!
//! It read the checksum an Amazon Data Firehose delivery leaves on the Amazon S3 object it
//! writes — a `CRC32` of the stored bytes, reported as a `FULL_OBJECT` one by every S3 read
//! path and by the listing. Amazon S3 is a DEPENDENCY of the Firehose service crate (the one
//! object store in this emulator is that service's, and a delivery writes its object there),
//! so that crate's own test target can mount the two services the flow spans on one engine:
//! the suite moved there verbatim, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/delivered_object_checksum.rs`,
//! with every row and every assertion it had.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
