// SPDX-License-Identifier: CC0-1.0

//! The policy-language version a MANAGED policy's document declares.
//!
//! The IAM JSON policy language publishes two `Version` values
//! (`::service_common::iam_policy::POLICY_VERSIONS`): the current one, and the one it
//! supersedes — "an earlier version of the policy language … do not use this version for
//! any new policies". A value outside both names a language nothing can read, which is the
//! shared value reading's own clause
//! (`::service_common::iam_policy::PolicyValueDefect::UnsupportedVersion`, reported as an
//! error in the policy's syntax).
//!
//! A document declaring the SUPERSEDED version is a different fact about it: the language
//! defines the value, but a MANAGED policy is held to the current language, so IAM refuses
//! the write with the modelled `MalformedPolicyDocumentException` and stores nothing — the
//! clause [`superseded_policy_language_version`] reads, worded by
//! [`superseded_policy_language_version_message`]. It is the ONE definition of that rule,
//! shared by both operations that write a managed policy's document (`CreatePolicy` and
//! `CreatePolicyVersion`), so one document is judged one way whichever of them was handed
//! it.
//!
//! A document declaring NO version is not this clause: the element is optional in the
//! language ("`Version` … is optional"), and the validator reads what a document DECLARES.

/// The current version of the IAM JSON policy language: the newest of the versions the
/// language publishes (`::service_common::iam_policy::POLICY_VERSIONS`, whose entries are
/// calendar dates, the current one first).
pub const CURRENT_POLICY_LANGUAGE_VERSION: &str = ::service_common::iam_policy::POLICY_VERSIONS[0];

/// How IAM words the refusal of a managed policy's document that declares a policy-language
/// version the current one supersedes: fixed text naming the version the language is at, and
/// nothing of the submitted document.
pub fn superseded_policy_language_version_message() -> String {
    format!("Policy document must be version {CURRENT_POLICY_LANGUAGE_VERSION} or greater.")
}

/// Whether `document` declares a policy-language version that
/// [`CURRENT_POLICY_LANGUAGE_VERSION`] supersedes.
///
/// The published versions are calendar dates, so comparing the declared text against the
/// current one orders them by date: a version the language defines and the current one is
/// newer than is the superseded one. A value the language does NOT define is not reported
/// here — that it names no policy language at all is the shared value reading's answer — and
/// neither is a document that declares no version or is no JSON object, which declare no
/// version to read.
pub fn superseded_policy_language_version(document: &str) -> bool {
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return false;
    };
    let Some(declared) = parsed
        .get("Version")
        .and_then(::serde_json::Value::as_str)
    else {
        return false;
    };
    ::service_common::iam_policy::POLICY_VERSIONS.contains(&declared)
        && declared < CURRENT_POLICY_LANGUAGE_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constant is the NEWEST published version, not a copy of one of them: the
    /// language's catalogue is the source
    /// (`::service_common::iam_policy::POLICY_VERSIONS`).
    #[test]
    fn the_current_version_is_the_newest_the_language_publishes() {
        let newest = ::service_common::iam_policy::POLICY_VERSIONS
            .iter()
            .max()
            .copied();
        assert_eq!(
            newest,
            Some(CURRENT_POLICY_LANGUAGE_VERSION),
            "case the published versions: expected the newest to be the current one, got \
             {newest:?}"
        );
    }

    /// RULE: a document declaring a published policy-language version older than the current
    /// one is the superseded case; one declaring the current version, a version the language
    /// does not define, or none at all is not.
    #[test]
    fn only_a_published_version_older_than_the_current_one_is_superseded() {
        // Rows differ along what the rule generalises over: which version is declared, where
        // in the document it sits, whether the value is a string at all, and whether the text
        // is a policy.
        let rows: [(&str, &str, bool); 10] = [
            (
                "the superseded published version",
                r#"{"Version":"2008-10-17","Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"*"}]}"#,
                true,
            ),
            (
                "the superseded version declared after the statements",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"*"}],"Version":"2008-10-17"}"#,
                true,
            ),
            (
                "the current version",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"*"}]}"#,
                false,
            ),
            (
                "no version element",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"*"}]}"#,
                false,
            ),
            (
                "a version the language does not define",
                r#"{"Version":"2011-01-01","Statement":[]}"#,
                false,
            ),
            (
                "a version newer than the current one",
                r#"{"Version":"2030-01-01","Statement":[]}"#,
                false,
            ),
            ("a version that is not a string", r#"{"Version":20081017}"#, false),
            ("a version declared as null", r#"{"Version":null}"#, false),
            ("a text that is no JSON object", "2008-10-17", false),
            ("a text that is not JSON at all", "{\"Version\":", false),
        ];

        for (case, document, expected) in rows {
            let superseded = superseded_policy_language_version(document);
            assert_eq!(
                superseded, expected,
                "case {case:?}: expected {expected}, got {superseded} for {document}"
            );
        }
    }

    /// The refusal names the version the language is at and nothing of the document.
    #[test]
    fn the_refusal_names_the_current_language_version() {
        let message = superseded_policy_language_version_message();
        assert_eq!(
            message, "Policy document must be version 2012-10-17 or greater.",
            "case the superseded-version refusal: got {message}"
        );
    }
}
