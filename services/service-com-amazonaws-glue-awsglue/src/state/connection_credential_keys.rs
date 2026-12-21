// SPDX-License-Identifier: CC0-1.0

//! The KEYS a connection's inline credential map may be addressed by.
//!
//! `AuthenticationConfigurationInput$CustomAuthenticationCredentials` is "the credentials used
//! when the authentication type is custom authentication", and its keys are the ones "the
//! connector itself defines" — so the key space is the CONNECTOR's, not the model's: the
//! catalog publishes one credential descriptor per key the connector of a type takes
//! ([`crate::state::ConnectorProfile::credentials`]), which is what a read of that type answers
//! under its custom-authentication properties and what a client builds its create from.
//!
//! A create or an update that states a credential under any other key states a member the
//! connector has no place for, so it is refused and nothing is stored
//! ([`crate::state::messages::credential_keys_not_allowed`]). A connector whose credential keys
//! the catalog publishes NONE of has no published key space to judge a request against — the
//! one thing known about such a connector is that its credentials are keyed by keys it defines
//! — so a create of one is left as it is sent.

use super::*;

/// The keys of `configuration`'s inline credential map that the connector of
/// `connection_type` does not publish, in the order the request's own map is read in; the
/// empty vector when every key is one the connector publishes, when the request states no
/// credential map at all, or when the catalog publishes no credential key for that connector.
///
/// The comparison is over the KEYS alone: what each credential is worth is the caller's, and
/// the catalog publishes nothing about a value.
#[must_use]
pub fn unpublished_credential_keys(
    connection_type: &str,
    configuration: &AuthenticationConfigurationInput,
) -> Vec<String> {
    let Some(stated) = configuration.custom_authentication_credentials.as_ref() else {
        return Vec::new();
    };
    let published = published_credential_keys(connection_type);
    if published.is_empty() {
        return Vec::new();
    }
    // A map is unordered, so the keys are reported in a settled order: two requests stating
    // the same unpublished keys are refused in the same words.
    let mut outside: Vec<String> = stated
        .keys()
        .filter(|key| !published.contains(&key.as_str()))
        .cloned()
        .collect();
    outside.sort();
    outside
}

/// The keys the connector of `connection_type` publishes its credential map under, as the
/// catalog records them — the empty slice for a connector the catalog publishes no credential
/// key for.
#[must_use]
pub fn published_credential_keys(connection_type: &str) -> Vec<&'static str> {
    connector_profile(connection_type)
        .map(|profile| {
            profile
                .credentials
                .iter()
                .map(|credential| credential.name)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A credential map keyed by the key the connector publishes passes, and one carrying any
    /// other key is reported with that key alone — the published key is not reported with it.
    #[test]
    fn only_the_keys_the_connector_does_not_publish_are_reported() {
        let configuration = |keys: &[&str]| AuthenticationConfigurationInput {
            authentication_type: Some(AUTHENTICATION_TYPE_CUSTOM.to_string()),
            custom_authentication_credentials: Some(
                keys.iter()
                    .map(|key| ((*key).to_string(), "a-credential".to_string()))
                    .collect(),
            ),
            ..Default::default()
        };
        let cases: &[(&str, &[&str], &[&str])] = &[
            // The connector's own key, which a create of that type is built with.
            ("APOLLO", &["apiKey"], &[]),
            // A key the connector does not publish, beside one it does.
            ("APOLLO", &["apiKey", "token"], &["token"]),
            // Several, reported in a settled order whatever order the map is read in.
            ("ANTHROPIC", &["token", "api_secret"], &["api_secret", "token"]),
            // A connector whose credential keys the catalog publishes none of: nothing to
            // judge the request against, so nothing is reported.
            ("SALESFORCE", &["anything"], &[]),
            // A type that is no connection type at all publishes no key either.
            ("NOT-A-CONNECTOR", &["api_key"], &[]),
        ];
        for (connection_type, stated, expected) in cases {
            let reported = unpublished_credential_keys(connection_type, &configuration(stated));
            assert_eq!(
                reported, *expected,
                "case {connection_type} {stated:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// The published keys are the catalog's own, so a connector reached with a key pair the
    /// product takes as a user name and a password publishes no credential key at all.
    #[test]
    fn the_published_keys_are_the_ones_the_catalog_records() {
        let cases: &[(&str, &[&str])] = &[
            ("APOLLO", &["apiKey"]),
            ("ANTHROPIC", &["apiKey"]),
            ("ADYEN", &["api_key"]),
            ("AIRSHIP", &["access_token"]),
            ("AMPLITUDE", &[]),
            ("DATADOG", &["API_KEY", "APPLICATION_KEY"]),
        ];
        for (connection_type, expected) in cases {
            let published = published_credential_keys(connection_type);
            assert_eq!(
                published, *expected,
                "case {connection_type}: expected {expected:?}, got {published:?}"
            );
        }
    }
}
