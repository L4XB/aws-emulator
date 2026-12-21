// SPDX-License-Identifier: CC0-1.0

//! What a refusal says when a member carries a value OUTSIDE the set its modelled enum
//! declares.
//!
//! A value outside an enum is refused at the request boundary
//! (`crate::service::refusal_for`, which reads the violated constraint off the model) and
//! again by the handler that reads the member, since a handler keeps its own invariant
//! explicit. Both answer the same error code, so both state the same sentence: each
//! message is worded here once, and nothing of the request reaches it — the value that
//! was refused is not named, because what a caller acts on is the set that would have
//! been accepted, or where that set is published.

use crate::ops::types::ORDER_ENUM_VALUES;

/// `InvalidFileModeException`'s message for a `fileMode` outside `FileModeTypeEnum`:
/// the failure, and then where the permissions a file may carry are listed.
///
/// FIXED text carrying no value from the request. The one place this crate words that
/// code, for the operation that writes one file, the operation that writes a list of
/// them, and every merge that sets a mode as part of resolving a conflict, so no two of
/// them can state it differently.
#[must_use]
pub fn invalid_file_mode_message() -> &'static str {
    "The file mode permission is not valid. For a list of valid file mode permissions, see the \
     AWS CodeCommit API Reference."
}

/// `InvalidOrderException`'s message for an `order` outside `OrderEnum`: the values the
/// member accepts, read off the enum the model declares
/// (`crate::ops::types::ORDER_ENUM_VALUES`), so the sentence cannot name a value the
/// service does not take or omit one it does.
///
/// Nothing of the request reaches it: the rejected value is not named, because the
/// sentence lists the values that would have been accepted instead. The one place this
/// crate words that code, so the request boundary and the handler that sorts a listing
/// state it identically.
#[must_use]
pub fn invalid_order_message() -> String {
    format!("Valid order values are {}", ORDER_ENUM_VALUES.join(", "))
}

#[cfg(test)]
mod tests {
    use super::{invalid_file_mode_message, invalid_order_message};

    /// The order refusal enumerates the enum's members, in the order the model declares
    /// them, and states nothing else.
    #[test]
    fn the_order_refusal_names_every_value_the_member_accepts() {
        let message = invalid_order_message();
        assert_eq!(
            message, "Valid order values are ascending, descending",
            "expected the sentence naming both order values, got {message:?}"
        );
    }

    /// The file mode refusal points at the published list rather than enumerating it,
    /// and names no value of its own.
    #[test]
    fn the_file_mode_refusal_points_at_the_published_list() {
        let message = invalid_file_mode_message();
        assert_eq!(
            message,
            "The file mode permission is not valid. For a list of valid file mode permissions, \
             see the AWS CodeCommit API Reference.",
            "expected the file mode sentence, got {message:?}"
        );
    }
}
