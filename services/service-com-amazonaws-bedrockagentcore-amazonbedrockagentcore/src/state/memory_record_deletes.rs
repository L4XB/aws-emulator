// SPDX-License-Identifier: CC0-1.0

//! The DELETE side of the long-term memory record plane: what a batch delete reports for an
//! entry whose `namespace` is stated in a form this plane does not take.
//!
//! The FORM itself is the plane's one namespace form ([`super::memory_namespaces`]): a path
//! wrapped in exactly one leading and one trailing `/`, which is how a namespace is stored
//! and how every namespace-scoped request has to state its scope. An entry stating another
//! form is not a refusal of the whole call: the batch reports that entry under
//! `failedRecords`, with the form requirement as its error, and applies every other entry —
//! which is what the two per-record outcome lists in the modelled output are for (source:
//! smithy_query query="operation" operation="BatchDeleteMemoryRecords").
//!
//! The per-entry outcome builder lives here because the OUTCOME shape is this operation's;
//! the form, its sentence and the status it is refused under are the plane's.

use crate::ops::types::MemoryRecordOutput;

use super::{
    namespace_form_error_message, MEMORY_RECORD_NAMESPACE_FORM_ERROR_CODE,
    MEMORY_RECORD_STATUS_FAILED,
};

/// The per-record outcome a batch reports for an entry whose `namespace` is stated in a form
/// this plane does not take.
///
/// The outcome carries the id the ENTRY named, as every per-record outcome does: that is how
/// a client tells which of the entries it listed was refused.
#[must_use]
pub fn memory_record_namespace_form_outcome(
    memory_record_id: &str,
    namespace: &str,
) -> MemoryRecordOutput {
    MemoryRecordOutput {
        memory_record_id: memory_record_id.to_string(),
        status: MEMORY_RECORD_STATUS_FAILED.to_string(),
        // `requestIdentifier` is "the client-provided identifier that was used to track this
        // record operation", and a delete entry carries no such member at all (source:
        // smithy_query query="shape" shape="MemoryRecordDeleteInput"), so no outcome of a
        // delete is tracked by one.
        request_identifier: None,
        error_code: Some(MEMORY_RECORD_NAMESPACE_FORM_ERROR_CODE),
        error_message: Some(namespace_form_error_message(namespace)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outcome quotes the namespace the entry stated and keeps the id it named.
    #[test]
    fn the_outcome_quotes_the_namespace_the_entry_stated() {
        let outcome = memory_record_namespace_form_outcome("mem-0001", "ledger");
        assert_eq!(
            outcome.error_message.as_deref(),
            Some("namespace 'ledger' is not normalized. Use one leading and one trailing '/'."),
            "expected the form requirement over the stated namespace, got {:?}",
            outcome.error_message
        );
        assert_eq!(
            outcome.memory_record_id, "mem-0001",
            "expected the id the entry named, got {:?}",
            outcome.memory_record_id
        );
        assert_eq!(
            outcome.error_code,
            Some(400),
            "expected the refused-value status, got {:?}",
            outcome.error_code
        );
    }
}
