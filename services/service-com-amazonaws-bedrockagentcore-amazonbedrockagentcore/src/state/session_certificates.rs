// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATES one session carries: how many a start may ask for, and which ones the
//! session it creates ends up holding.
//!
//! `StartBrowserSession` and `StartCodeInterpreterSession` both take `certificates`, "a list of
//! certificates to install in the … session" (source: smithy_query query="operation"
//! operation="StartBrowserSession,StartCodeInterpreterSession"), and both planes answer two
//! questions about that list before a session exists:
//!
//! * HOW MANY a start may ask for. The modelled `Certificates` list admits 1..200 entries
//!   (source: smithy_query query="shape" shape="Certificates"), and the service's own quota is
//!   lower ([`MAX_SESSION_CERTIFICATES`]), so a request above it is the modelled input failure
//!   and no session is created. The quota is a SERVICE rule above the model, so it is stated
//!   here once for both planes rather than per operation.
//! * WHICH ONES the session holds. The tool a session runs on carries certificates of its own —
//!   `CreateBrowser$certificates` is persisted on the browser the control plane owns — and they
//!   are installed in every session of that tool, so a session holds the TOOL's certificates
//!   first and the ones its own start asked for after them ([`session_certificates`]). That is
//!   the list every read of the session reports.

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use crate::ops::types::{Certificate, CertificateLocation, SecretsManagerLocation};

/// The most certificates ONE session may be started with.
///
/// A SERVICE quota above the model's own bound (the `Certificates` list is `@length` 1..200):
/// recorded behaviour puts the limit at ten per session, with a start above it refused and no
/// session created.
pub const MAX_SESSION_CERTIFICATES: usize = 10;

/// The request member both starts carry the list in, as a `fieldList` entry names one.
pub const CERTIFICATES_MEMBER: &str = "certificates";

/// How a start naming more certificates than one session may hold says so: the count the
/// request carried and the quota it passed, then the sentence a caller acts on.
///
/// FIXED text around two values — the submitted count, which is the request's own, and the
/// quota, which is this service's ([`MAX_SESSION_CERTIFICATES`]). The two clauses are joined by
/// a COMMA, as the recorded refusal of an over-quota start punctuates them.
#[must_use]
pub fn too_many_certificates_message(submitted: usize) -> String {
    format!(
        "Number of certificates ({submitted}) exceeds the maximum allowed \
         ({MAX_SESSION_CERTIFICATES}), You can add a maximum of {MAX_SESSION_CERTIFICATES} \
         certificates."
    )
}

/// `Err(the sentence)` when `certificates` names more certificates than one session may hold.
///
/// A start that names none, and one inside the quota, is nothing to refuse: the list's own
/// lower bound is the model's and is applied by the request walk before any handler runs.
pub fn certificates_within_the_quota(
    certificates: Option<&[Certificate]>,
) -> Result<(), String> {
    let submitted = certificates.map_or(0, <[Certificate]>::len);
    if submitted > MAX_SESSION_CERTIFICATES {
        return Err(too_many_certificates_message(submitted));
    }
    Ok(())
}

/// The certificates the session a start creates HOLDS: the ones its tool carries, then the ones
/// the request asked for, in each list's own order.
///
/// `None` when neither carries any, so a session that installs nothing reports no list at all
/// rather than an empty one.
#[must_use]
pub fn session_certificates(
    tool: &[Certificate],
    requested: Option<&[Certificate]>,
) -> Option<Vec<Certificate>> {
    let mut held: Vec<Certificate> = tool.to_vec();
    held.extend(requested.unwrap_or_default().iter().cloned());
    (!held.is_empty()).then_some(held)
}

/// The certificates the BROWSER `browser_identifier` carries, read off the component that owns
/// browsers — the AgentCore control plane, whose `CreateBrowser` persisted them.
///
/// A browser that carries none, an identifier naming no browser (which the start resolves
/// separately, [`super::resolve_browser`]) and a deployment with no control plane mounted all
/// answer none: a session then holds exactly what its own start asked for.
///
/// The two models declare the same `Certificate` shape in their own namespaces, so each entry is
/// carried over by the one thing it holds — the ARN of the secret the material lives in.
#[must_use]
pub fn browser_tool_certificates<Eng: Send + Sync + 'static>(
    engine: &Eng,
    browser_identifier: &str,
) -> Vec<Certificate> {
    let Some(control) = control_plane::state::service_state(engine) else {
        return Vec::new();
    };
    let store = control.lock();
    let Some(browser) = store.browsers.get(browser_identifier) else {
        return Vec::new();
    };
    browser
        .certificates
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|certificate| {
            let control_plane::ops::types::CertificateLocation::secretsManager(location) =
                &certificate.location;
            Certificate {
                location: CertificateLocation::secretsManager(SecretsManagerLocation {
                    secret_arn: location.secret_arn.clone(),
                }),
            }
        })
        .collect()
}

/// The secret each certificate of `certificates` references, in the list's own order.
///
/// A `Certificate` holds exactly one thing — the location of the material, which is a Secrets
/// Manager secret ARN — so this list is what makes two certificate lists the SAME list, which
/// is what a replayed idempotency token is judged by
/// ([`super::CodeInterpreterSessionRecord::started_as_asked`]).
#[must_use]
pub fn certificate_secret_arns(certificates: Option<&Vec<Certificate>>) -> Vec<String> {
    certificates
        .map(|held| {
            held.iter()
                .map(|certificate| {
                    let CertificateLocation::secretsManager(location) = &certificate.location;
                    location.secret_arn.clone()
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One certificate naming `secret_arn`.
    fn certificate(secret_arn: &str) -> Certificate {
        Certificate {
            location: CertificateLocation::secretsManager(SecretsManagerLocation {
                secret_arn: secret_arn.to_string(),
            }),
        }
    }

    /// The secret each entry of `held` names, which is what a session's certificate list is
    /// read back as.
    fn named(held: &[Certificate]) -> Vec<String> {
        held.iter()
            .map(|certificate| {
                let CertificateLocation::secretsManager(location) = &certificate.location;
                location.secret_arn.clone()
            })
            .collect()
    }

    /// RULE: a start may name at most the service's quota of certificates; one above it is
    /// refused in a sentence carrying the submitted count and that quota.
    ///
    /// The rows span what the rule generalises over: no list at all, one entry, the quota
    /// exactly, one past it, and far past it.
    #[test]
    fn a_start_may_name_at_most_the_services_quota_of_certificates() {
        let certificates: Vec<Certificate> = (0..(MAX_SESSION_CERTIFICATES * 3))
            .map(|index| certificate(&format!("arn:aws:secretsmanager:us-east-1:000000000000:secret:ca-{index}")))
            .collect();

        // (case, how many the start names, whether it is refused)
        let rows: &[(&str, Option<usize>, bool)] = &[
            ("no certificates at all", None, false),
            ("one certificate", Some(1), false),
            ("the quota exactly", Some(MAX_SESSION_CERTIFICATES), false),
            ("one past the quota", Some(MAX_SESSION_CERTIFICATES + 1), true),
            ("far past the quota", Some(MAX_SESSION_CERTIFICATES * 3), true),
        ];
        for (case, count, refused) in rows {
            let named = count.map(|count| &certificates[..count]);
            let answered = certificates_within_the_quota(named);
            assert_eq!(
                answered.is_err(),
                *refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
            if let Err(said) = answered {
                let expected = format!(
                    "Number of certificates ({}) exceeds the maximum allowed (10), You can add a \
                     maximum of 10 certificates.",
                    count.unwrap_or_default()
                );
                assert_eq!(
                    said, expected,
                    "case {case:?}: expected {expected:?}, got {said:?}"
                );
            }
        }
    }

    /// One row of [`a_session_holds_the_tools_certificates_first`]: the case, the tool's
    /// certificates, the ones the start asked for, and the secrets the session must report.
    type MergeRow = (
        &'static str,
        Vec<Certificate>,
        Option<Vec<Certificate>>,
        Option<Vec<&'static str>>,
    );

    /// RULE: a session holds the tool's certificates first and the ones its own start asked for
    /// after them, and a session that installs none reports no list.
    ///
    /// The rows span what the rule generalises over: which side carries entries, and how many
    /// each side carries.
    #[test]
    fn a_session_holds_the_tools_certificates_first() {
        let tool = vec![certificate("arn:tool:one"), certificate("arn:tool:two")];
        let asked = vec![certificate("arn:session:one")];

        // (case, the tool's certificates, the ones the start asked for, what the session holds)
        let rows: Vec<MergeRow> = vec![
            ("neither side carries one", Vec::new(), None, None),
            (
                "the start alone",
                Vec::new(),
                Some(asked.clone()),
                Some(vec!["arn:session:one"]),
            ),
            (
                "the tool alone",
                tool.clone(),
                None,
                Some(vec!["arn:tool:one", "arn:tool:two"]),
            ),
            (
                "both, tool first",
                tool.clone(),
                Some(asked.clone()),
                Some(vec!["arn:tool:one", "arn:tool:two", "arn:session:one"]),
            ),
            (
                "an empty list from the start",
                tool.clone(),
                Some(Vec::new()),
                Some(vec!["arn:tool:one", "arn:tool:two"]),
            ),
        ];
        for (case, tool, requested, expected) in rows {
            let held = session_certificates(&tool, requested.as_deref());
            let reported = held.as_deref().map(named);
            let expected = expected.map(|names| {
                names
                    .into_iter()
                    .map(str::to_string)
                    .collect::<Vec<String>>()
            });
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
