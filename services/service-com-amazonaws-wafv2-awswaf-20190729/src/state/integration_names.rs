// SPDX-License-Identifier: CC0-1.0

//! The HOSTS this account's client application integration is published under, as the
//! components that RESOLVE a name inside this emulator answer them.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` and
//! `GetWebACLResponse$ApplicationIntegrationURL` publish WAF's integration host grammar —
//! the account's integration id, the Region of the namespace the call addressed and the label
//! naming WHICH integration — over an address of this emulator's own
//! ([`super::application_integration_url`]). A client that reads such a member RESOLVES that
//! host and then fetches from it, so the name has to be one something here answers: this
//! module is that half of the published value, recorded in the register every resolver of this
//! emulator asks ([`::service_common::published_resource_names`]).
//!
//! What it answers is one fact: a host whose leading label is this account's integration id and
//! whose third label names one of the two integrations WAF publishes is answered with the
//! interface the core binds its listeners on — the address this emulator serves the integration
//! documents at ([`crate::service::captcha_integration`]), which answers the integration's path
//! at whatever authority a request reached this process at. Every other name is one this service
//! says nothing about: WAF publishes no zone of its own here, the published name sits in the
//! zone the OPERATOR serves this emulator under, so a name outside the integration's own form is
//! left to the resolver that asked.
//!
//! Nothing here resolves, dials or opens anything: the register hands back an address, and the
//! resolver that asked answers with it.

use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};

use super::{captcha_integration_id, CAPTCHA_SDK_LABEL, CHALLENGE_SDK_LABEL};

/// The SigV4 signing name of this service, which is the key it records its published names
/// under — one entry per service, so mounting this service again records the same reading.
const SIGNING_NAME: &str = "wafv2";

/// How many labels an integration host carries at least: the integration id, the Region, the
/// integration's own label, and the zone the emulator is served under.
const INTEGRATION_HOST_LABELS: usize = 4;

/// Record this service as the publisher of its integration hosts on `engine`, so every resolver
/// of this emulator answers them with the address the integration is served at.
///
/// Called when the service is mounted; mounting it again records the same reading. Nothing is
/// recorded on an engine that vends no register, where such a name is simply one no service
/// covers, as it was before one existed.
pub fn register_published_integration_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    register.registering(SIGNING_NAME, Arc::new(PublishedIntegrationNames));
}

/// The integration hosts this service publishes. It holds no state: the integration is a
/// property of the ACCOUNT ([`captcha_integration_id`]) and is served at the front door, so one
/// reading answers for every caller.
#[derive(Debug)]
struct PublishedIntegrationNames;

impl PublishedResourceNames for PublishedIntegrationNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        names_an_integration(name)
            .then(|| PublishedNameAnswer::Addresses(vec![::emulator_server::DEFAULT_BIND_ADDRESS]))
    }
}

/// Whether `name` is a host one of this account's integrations is published under: the
/// account's integration id as the leading label, a Region label behind it, and then the label
/// naming which integration WAF publishes there.
///
/// The zone behind those labels is the OPERATOR's — the address this emulator is served at
/// decides it ([`super::application_integration_url`]) — so it is not read here; what makes the
/// name this service's is the integration it names.
#[must_use]
pub fn names_an_integration(name: &str) -> bool {
    let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = asked.split('.').collect();
    if labels.len() < INTEGRATION_HOST_LABELS {
        return false;
    }
    let integration = labels.first().is_some_and(|label| *label == captcha_integration_id());
    let published = labels
        .get(2)
        .is_some_and(|label| *label == CAPTCHA_SDK_LABEL || *label == CHALLENGE_SDK_LABEL);
    let region = labels.get(1).is_some_and(|label| !label.is_empty());
    integration && region && published
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a host this account's client application integration is published under resolves,
    /// inside this emulator, to the interface the core binds its listeners on — which is where
    /// the integration's documents are served — and every other name is one this service answers
    /// nothing for.
    ///
    /// The rows span what the reading generalises over: both integrations WAF publishes, the
    /// zone the operator serves this emulator under (the loopback zone, a name of their own, one
    /// carrying a port-less single label), the Region label, the spellings a resolver may hand a
    /// name in (fully qualified, in another case) — and the names outside the class: another
    /// account's integration id, a label that is no integration of this account, an integration
    /// label WAF does not publish, and the zone on its own.
    #[test]
    fn an_integration_host_resolves_to_the_address_the_integration_is_served_at() {
        let engine = ::engine::InMemoryEngine::new();
        register_published_integration_names(&engine);
        let register =
            PublishedResourceNameRegister::of(&engine).expect("the engine vends the register");
        let id = captcha_integration_id();
        let elsewhere = "0".repeat(id.chars().count());
        // (case, the name asked about, whether this service publishes it)
        let rows: &[(&str, String, bool)] = &[
            (
                "the CAPTCHA integration over the loopback zone",
                format!("{id}.us-west-2.{CAPTCHA_SDK_LABEL}.localhost"),
                true,
            ),
            (
                "the intelligent-threat SDK over the loopback zone",
                format!("{id}.us-west-2.{CHALLENGE_SDK_LABEL}.localhost"),
                true,
            ),
            (
                "the same name in another Region",
                format!("{id}.eu-central-1.{CAPTCHA_SDK_LABEL}.localhost"),
                true,
            ),
            (
                "a zone an operator serves this emulator under",
                format!("{id}.us-west-2.{CAPTCHA_SDK_LABEL}.waf.internal"),
                true,
            ),
            (
                "the same name fully qualified and in upper case",
                format!("{}.US-WEST-2.{CAPTCHA_SDK_LABEL}.LOCALHOST.", id.to_uppercase()),
                true,
            ),
            (
                "an integration id that is not this account's",
                format!("{elsewhere}.us-west-2.{CAPTCHA_SDK_LABEL}.localhost"),
                false,
            ),
            (
                "an integration label WAF publishes nothing under",
                format!("{id}.us-west-2.console.localhost"),
                false,
            ),
            (
                "the integration id with no Region and no label",
                format!("{id}.localhost"),
                false,
            ),
            ("the zone on its own", "localhost".to_string(), false),
            ("a name of somebody else's zone", "waf.example.com".to_string(), false),
            ("no name at all", String::new(), false),
        ];
        for (case, name, published) in rows {
            let answered = register.answer(name);
            let expected = published.then(|| {
                PublishedNameAnswer::Addresses(vec![::emulator_server::DEFAULT_BIND_ADDRESS])
            });
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
            // The same reading, as the resolvers that only want an address ask it.
            assert_eq!(
                !register.addresses_of(name).is_empty(),
                *published,
                "case {case:?}: expected {name:?} to resolve {published}, got {:?}",
                register.addresses_of(name)
            );
        }
    }

    /// RULE: the name every published integration URL carries is one this register answers, so
    /// the address the member names leads back to the process that serves the integration.
    ///
    /// The rows span the addresses a call can be answered at, which is what decides the zone the
    /// published labels are written over.
    #[test]
    fn every_published_integration_url_names_a_host_this_emulator_answers_for() {
        let engine = ::engine::InMemoryEngine::new();
        register_published_integration_names(&engine);
        let register =
            PublishedResourceNameRegister::of(&engine).expect("the engine vends the register");
        for (case, base) in [
            ("a loopback address with a port", "https://127.0.0.1:9297"),
            ("a name an operator serves this emulator under", "https://waf.internal:8443"),
            ("such a name on no port", "https://waf.internal"),
            (
                "an emulator served on no port at all",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
            ),
        ] {
            for (form, published) in [
                (
                    "the CAPTCHA integration",
                    super::super::application_integration_url(base, "us-west-2"),
                ),
                (
                    "the intelligent-threat SDK integration",
                    super::super::sdk_integration_url(base, "us-west-2"),
                ),
            ] {
                let host = published_host(&published);
                assert!(
                    !register.addresses_of(host).is_empty(),
                    "case {case:?} / {form:?}: the published host {host:?} must be one this \
                     emulator answers for, got {published:?}"
                );
            }
        }
    }

    /// The HOST a published URL names: its authority up to the path, without the port.
    fn published_host(published: &str) -> &str {
        let after_scheme = published
            .split_once("://")
            .map_or(published, |(_scheme, rest)| rest);
        let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
        ::service_common::data_plane_addressing::host_only(authority)
    }
}
