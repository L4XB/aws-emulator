// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a PAGINATION TOKEN it cannot resume a listing from.
//!
//! Every paginated operation of this service cuts one total order into pages and names
//! the next page with a token taken from that order, so a token it cannot place in the
//! order it is given back against — one this service never issued, one garbled in
//! transit, one whose record has since gone — names no page boundary and the listing
//! cannot be resumed from it.
//!
//! The refusal is stated with ONE fixed sentence ([`INVALID_PAGINATION_TOKEN_MESSAGE`]),
//! which carries no variable part at all: it names neither the operation nor the token,
//! because the token a caller sent back is already in that caller's hand and a message
//! that interpolated it would differ on every call. Clients and tests branch on this
//! sentence to tell an unusable pagination token from every other refusal of a
//! well-formed argument, which is why it is stated once here rather than worded by each
//! operation that decodes a token.

/// The message this service refuses a pagination token it cannot resume from with.
///
/// OBSERVED: the whole `Message` of the `400` a paginated listing of this service
/// answers a token it cannot place with. The sentence is fixed text, punctuation
/// included.
pub const INVALID_PAGINATION_TOKEN_MESSAGE: &str = "Pagination Token is invalid.";
