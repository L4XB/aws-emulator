// SPDX-License-Identifier: CC0-1.0

//! Removed: a resolved container image path keeps the registry and the repository the caller
//! specified, so there is nothing here to rewrite one into another registry's address.
//!
//! `DeployedImage` states the resolution in so many words — an image path given as
//! `registry/repository[:tag]` "resolves to a path of the form `registry/repository[@digest]`"
//! (`smithy_query(query="shape",shape="DeployedImage")`) — and that resolution is
//! [`super::image_at_digest`], which only replaces the tag with the digest the image resolved
//! to. This module is no longer part of the crate; the address Amazon ECR of this emulator
//! serves a registry at is that service's own value to publish (`Repository$repositoryUri`).
