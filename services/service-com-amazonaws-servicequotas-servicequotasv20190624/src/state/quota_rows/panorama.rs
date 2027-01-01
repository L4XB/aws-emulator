// SPDX-License-Identifier: CC0-1.0

//! AWS Panorama's published default-quota catalog.

use super::*;

/// The rate AWS Panorama publishes for the DEPLOYMENT plane of a device.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the deployment
/// plane at this figure.
const PANORAMA_DEPLOYMENT_RATE: f64 = 200.0;

/// The requests per second AWS Panorama publishes for the rate of ONE of its control-plane
/// APIs.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the package read,
/// the device provisioning and the node-from-template job at this figure. It is held once here
/// so every row of the class carries the rate this service publishes for the class rather than a
/// number chosen per row.
const PANORAMA_API_REQUEST_RATE: f64 = 1.0;

/// The sentence AWS Panorama publishes for one of its planes: what the plane counts, then the
/// clause naming what a client may do with that many of them and where.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the node-package
/// plane as exactly this sentence around `node packages` and `create in this account in the
/// current AWS Region`, and the deployment plane as it around `times` and `deploy an application
/// per day, per device`. Those two rows are a COUNT and a RATE, so the sentence is the one form
/// this whole catalog is worded in — which is why one constructor fills it and two rows of the
/// service cannot drift apart.
fn panorama_plane_description(counted: &str, allowance: &str) -> String {
    format!("The maximum number of {counted} that you can {allowance}.")
}

/// One plane AWS Panorama publishes as a COUNT, with the sentence this service words such a
/// plane in.
///
/// Panorama publishes every row of its catalog as NOT adjustable and over no window at all, and
/// describes it in the one voice above ([`panorama_plane_description`]), so one constructor
/// fills the class and two counted rows cannot drift apart. `counted` is the plane as the
/// sentence words it and `allowance` the clause that closes it.
fn panorama_counted_plane(
    code: &str,
    quota_name: &str,
    counted: &str,
    allowance: &str,
    limit: f64,
) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .fixed()
        .describe(&panorama_plane_description(counted, allowance))
}

/// One control-plane API's REQUEST RATE, as AWS Panorama publishes the class: the operation's
/// own name in the `Rate of <Api> API requests` form, this service's per-API rate
/// ([`PANORAMA_API_REQUEST_RATE`]) and this service's own sentence around the calls it serves
/// per second, published as not adjustable and over no window at all — the recorded rows of this
/// catalog carry none.
///
/// UNSOURCED MEMBER for every row of the class: the sentence AWS publishes under a rate code of
/// this service is not among the data available here — the recorded listing of this code reports
/// the text this catalog had published under `L-02C701B0` as a divergence — so a rate row carries
/// the sentence of its CLASS — this catalog's one voice ([`panorama_plane_description`]) around
/// the calls the row throttles — rather than a wording chosen per row, and it is replaced the
/// moment its own sentence can be sourced.
fn panorama_api_rate(code: &str, api_name: &str) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        PANORAMA_API_REQUEST_RATE,
    )
    .code(code)
    .fixed()
    .describe(&panorama_plane_description(
        &format!("{api_name} API requests"),
        "make per second",
    ))
}

/// AWS Panorama's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `panorama` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code panorama` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, the `Gigabytes` unit of the one row published
/// as a SIZE beside the unitless counts, that the class is published as NOT adjustable, that a
/// row of this catalog publishes no window and no usage series, and the sentence the node-package
/// and deployment planes are published with — the form every row below is worded in
/// ([`panorama_plane_description`]).
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names — the code is the only thing that says which plane a row is
/// for — so those rows are left to the default-quota-set gap rather than published under a code
/// guessed at here.
pub(in crate::state) fn panorama_quotas() -> Vec<QuotaRow> {
    vec![
        // The node-PACKAGE plane of the account, the one row of this catalog whose own sentence
        // is sourced.
        panorama_counted_plane(
            "L-060C17BA",
            "Node packages",
            "node packages",
            "create in this account in the current AWS Region",
            50.0,
        ),
        // The application plane of ONE DEVICE, counted on the appliance rather than on the
        // account.
        // UNSOURCED MEMBER: the clause AWS closes this row's sentence with is not among the data
        // available here, so it names the plane the row itself is counted on — the single device
        // — in the voice of the sourced rows above, and the row is replaced the moment its own
        // sentence can be sourced.
        panorama_counted_plane(
            "L-90577688",
            "Applications per device",
            "applications",
            "deploy to a device",
            10.0,
        ),
        // The SIZE of one package's artifact, which this service publishes in gigabytes rather
        // than as a count — so its sentence states the published maximum SIZE of that artifact
        // rather than a number of them.
        quota("Package artifact size", 8.0)
            .code("L-BB504503")
            .unit("Gigabytes")
            .fixed()
            .describe("The maximum size of a node package artifact."),
        // The DEPLOYMENT plane of one device, whose own sentence is sourced.
        panorama_counted_plane(
            "L-F66DA511",
            "Rate of deployments",
            "times",
            "deploy an application per day, per device",
            PANORAMA_DEPLOYMENT_RATE,
        ),
        // The rate of the package READ, of the node-from-template JOB and of DEVICE
        // PROVISIONING: the three control-plane APIs this catalog publishes a rate for.
        panorama_api_rate("L-02C701B0", "DescribePackage"),
        panorama_api_rate("L-601BD122", "CreateNodeFromTemplateJob"),
        // The ASSET plane of one package.
        // UNSOURCED MEMBER: as with the per-device row above, the clause that closes this
        // sentence is not sourced, so it names the plane the row is counted on — one node
        // package — in the voice of the sourced rows.
        panorama_counted_plane(
            "L-2D9523BB",
            "Assets per package",
            "assets",
            "add to a node package",
            50.0,
        ),
        panorama_api_rate("L-BFD4B771", "ProvisionDevice"),
    ]
}
