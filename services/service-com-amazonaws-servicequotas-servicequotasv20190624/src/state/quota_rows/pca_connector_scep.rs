// SPDX-License-Identifier: CC0-1.0

//! The Private CA Connector for Simple Certificate Enrollment Protocol's published
//! default-quota catalog.

use super::*;

/// The requests per second this connector publishes for one of its CHALLENGE-plane operations.
///
/// SOURCE: the recorded default-quota listing of `pca-connector-scep`, which publishes the
/// challenge the protocol mints and the connector delete at this figure. It is held once here so
/// a row of that plane whose own figure that evidence does not state carries the rate this
/// connector publishes for the class rather than a number chosen per row, and such a row is
/// replaced the moment its own figure can be sourced.
const PCA_CONNECTOR_SCEP_CONTROL_PLANE_RATE: f64 = 5.0;

/// The sentence this connector publishes for a per-API REQUEST-RATE quota: the operation it
/// throttles, and the plane the calls are served on — what the CONNECTOR can perform in the
/// Region the call is made in, rather than what an account may make.
///
/// SOURCE: the recorded default-quota listing of `pca-connector-scep`, whose enrolment-request
/// row is published with exactly this sentence around that operation's own name. It is the
/// wording of the whole class, so one constructor fills it and two rows of the class cannot
/// drift apart. It is NOT the sentence other services word the same fact with
/// ([`request_rate_description`], [`api_rate_description`]): pick the one the service's own
/// recorded rows carry.
fn pca_connector_scep_rate_description(api_name: &str) -> String {
    format!(
        "The maximum number of {api_name} requests per second that your connector can perform \
         in the current Region."
    )
}

/// One per-API REQUEST-RATE quota of this connector: the requests per second it serves calls of
/// one operation at.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `Rate of <Api> requests`, the window is one second, the unit is the
/// countable `None`, this connector publishes the class as adjustable and describes it in the
/// one sentence above — so one constructor fills them and two rows of the class cannot drift
/// apart, the way the sibling connector's own constructor does for its catalog and
/// [`super::request_rate`] for the services whose rate rows word the same fact their own way.
///
/// The row publishes no usage series: the `AWS/Usage` series these calls are counted on is not
/// among the data available here, so a row of the class carries the members that are sourced
/// rather than a series another service's class is built with.
fn pca_connector_scep_request_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), per_second)
        .code(code)
        .period(1, "SECOND")
        .describe(&pca_connector_scep_rate_description(api_name))
}

/// The Private CA Connector for Simple Certificate Enrollment Protocol's published default-quota
/// catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `pca-connector-scep` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code pca-connector-scep`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` throttles
/// which operation, the rate published under it, its one-second window, its `None` unit, that
/// the class is published as adjustable and the sentence the enrolment request is published with
/// — the form every row below is worded in ([`pca_connector_scep_rate_description`]).
///
/// Unlike the sibling connector's catalog, this one publishes its operations at rates of their
/// own — the challenge the protocol mints and the connector delete are published far below the
/// tag write — so the rate is a member of each row rather than one figure held for the class.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This connector's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// operation it throttles — the throttled operation is what every member of a row of this class
/// is built from — so those rows are left to the default-quota-set gap rather than published
/// under a guessed operation.
pub(in crate::state) fn pca_connector_scep_quotas() -> Vec<QuotaRow> {
    vec![
        // The CHALLENGE METADATA read of the control plane.
        // UNSOURCED MEMBERS: the recorded listing states this code's operation but neither a
        // figure nor a sentence of its own for it, so the row carries the rate this connector
        // publishes for the rest of its challenge plane
        // ([`PCA_CONNECTOR_SCEP_CONTROL_PLANE_RATE`]) and the sentence of its class, rather than a
        // number and a wording chosen here.
        pca_connector_scep_request_rate(
            "L-2F85730F",
            "GetChallengeMetadata",
            PCA_CONNECTOR_SCEP_CONTROL_PLANE_RATE,
        ),
        // The CA certificate read of the protocol's own endpoint, published above the enrolment
        // request beside it.
        pca_connector_scep_request_rate("L-5967BA28", "GetCACert", 20.0),
        pca_connector_scep_request_rate("L-A0B79F1B", "PKCSReq", 10.0),
        // The connector DELETE, published at the control plane's own rate.
        pca_connector_scep_request_rate(
            "L-A87A2654",
            "DeleteConnector",
            PCA_CONNECTOR_SCEP_CONTROL_PLANE_RATE,
        ),
        // The TAG write of the control plane, published far above them.
        pca_connector_scep_request_rate("L-F4B10249", "TagResource", 50.0),
        // The CHALLENGE the connector mints for an enrolment.
        pca_connector_scep_request_rate(
            "L-F76F0010",
            "CreateChallenge",
            PCA_CONNECTOR_SCEP_CONTROL_PLANE_RATE,
        ),
    ]
}
