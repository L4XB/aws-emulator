// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this service names its error SHAPE: in BOTH places a rendered JSON
//! failure can name it — the `x-amzn-errortype` response header and the body's `__type`
//! discriminator — with the same bare shape name in each.
//!
//! The recorded wire for this service carries both: a modelled-exception response is a JSON
//! object whose `__type` names the exception shape beside that shape's own modelled members
//! (`message`, and `resourceId`/`resourceType` where the shape declares them), and the same
//! name travels in the header. A client that discriminates a failure from the body — the
//! documented fallback when the error code is not read from the header — therefore reads the
//! same code as one that reads the header, so a not-found can be told from a validation
//! failure, a conflict or a throttle.
//!
//! That is exactly what the framework's shared `restJson1` renderers write, at every layer a
//! failure of this service is rendered by: the modelled error an operation answers, and the
//! refusal, routing failure or transport failure the generated definition renders itself. So
//! this service takes the framework's rendering unchanged — it overrides neither the protocol
//! nor the definition's error renderers — and this module only NAMES the two places and the
//! one reading of them, so a suite asserting the rule reads them from the one place in the
//! tree that owns them ([`::service_common::error_type_locator`]) rather than from a literal
//! of its own.

/// The header a REST-JSON client resolves a failure's error shape from.
pub use ::service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The member a JSON error envelope names that same shape in.
pub use ::service_common::error_type_locator::SHAPE_DISCRIMINATOR;
