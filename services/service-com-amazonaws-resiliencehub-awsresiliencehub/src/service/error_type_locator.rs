// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this service names its error SHAPE: in the `x-amzn-errortype` response
//! header ALONE, which is the place this service's `restJson1` wire carries it.
//!
//! The body of such a failure carries the error shape's own modelled members and nothing
//! else; the [`SHAPE_DISCRIMINATOR`] member belongs to the AWS JSON protocol family, which
//! names the shape in the body because it publishes no such header. What that body carries,
//! why, and the seams it is carried at are [`super::rest_json_error_body`]'s.
//!
//! This module only NAMES the header a failure of this service names its shape in, and the
//! member it does NOT name it in, so a suite asserting either reads it from the one place in
//! the tree that owns both ([`::service_common::error_type_locator`]) rather than from a
//! literal of its own.

/// The header a REST-JSON client resolves a failure's error shape from — the one place a
/// failure of this service names it.
pub use ::service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The member an AWS JSON error envelope names that same shape in, which a failure of this
/// service does NOT carry: named here so a suite can assert its absence.
pub use ::service_common::error_type_locator::SHAPE_DISCRIMINATOR;
