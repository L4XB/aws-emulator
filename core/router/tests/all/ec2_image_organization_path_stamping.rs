// SPDX-License-Identifier: CC0-1.0

//! No suite: the cover for the organization path an AMI records lives in the EC2 crate, at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/image_organization_path_stamping.rs`.
//!
//! That cover needs two services — EC2 records
//! `Image$OwnerOrganizationPaths` from the organization AWS Organizations owns — so it mounts
//! both on one engine, exactly as `core/router/src/lib.rs` mounts them. It does so from the EC2
//! crate, which takes the Organizations service as a test-only dependency the way it already
//! takes KMS, Resource Groups, Amazon S3 and the others, because this test crate's `all`
//! binary links every service and every suite and is at the link ceiling the release is built
//! under: a suite added here does not link, whatever it asserts.
//!
//! This file carries no `mod`, no test and no helper, so it adds nothing to that binary. It
//! stays as the pointer to where the cover went, for anyone who looks for it here first.
