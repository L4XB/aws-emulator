// SPDX-License-Identifier: CC0-1.0

//! AWS Application Discovery Service's published default-quota catalog.

use super::*;

/// AWS Application Discovery Service's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `discovery` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// sentence AWS publishes for it where that listing states one, its limit, its unit and
/// its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it. The other quotas that listing carries — the ones under a code
/// whose published name and limit no source available here states — are left to the
/// default-quota-set gap rather than published under a guessed fact.
pub(in crate::state) fn discovery_quotas() -> Vec<QuotaRow> {
    vec![
        // The IMPORTED-SERVER plane of the account, which AWS publishes as adjustable,
        // beside the application plane it publishes as fixed: one service's rows differ in
        // adjustability, so each carries its own published flag. The application plane's
        // sentence states what a client can do when it reaches the quota, which is the
        // service's own published text rather than the counted phrase of the other row.
        quota("Imported servers per account", 10_000.0)
            .code("L-E92F1B88")
            .describe("The maximum number of imported servers per account."),
        quota("Applications per account", 1_000.0)
            .code("L-F2981287")
            .fixed()
            .describe(
                "The maximum number of applications per account. If you reach this quota, \
                 and want to import new applications, you can delete existing \
                 applications in the Migration Hub console or by using the \
                 DeleteApplications API action.",
            ),
        // The AGENT fleet planes of the account — the agents collecting data and the ones
        // that only heartbeat — and the server plane of ONE application: plain counts,
        // each published as NOT adjustable, which is how this service's listing publishes
        // these rows. Each carries the sentence AWS publishes under its own code, worded
        // around the fleet or the application the plane is counted on, so the active and
        // the inactive agent planes are told apart by their text as well as their code.
        quota("Active agents sending data to the service", 1_000.0)
            .code("L-AD9963F2")
            .fixed()
            .describe("The maximum number of active agents sending data to the service."),
        quota("Inactive agents heartbeating but not collecting data", 10_000.0)
            .code("L-5BC4442B")
            .fixed()
            .describe(
                "The maximum number of inactive agents heartbeating but not collecting \
                 data.",
            ),
        quota("Servers per application", 400.0)
            .code("L-B88D303A")
            .fixed()
            .describe(
                "The maximum number of servers that can be associated with a single \
                 application.",
            ),
        // The TAG plane of ONE server, and the IMPORT planes of the account: the server
        // records an account may hold imported and the import records it may delete in a
        // day. All three are published as NOT adjustable, the way this service publishes
        // the planes above. The tag and imported-record rows carry the sentences the
        // recorded listing states under their own codes; the daily deletion row's own
        // sentence is not among the data available here, so it carries none rather than one
        // worded here — the counted sentence of the imported-record row states the plane it
        // is published for and says nothing about the day the deletions are counted over.
        quota("Tags per server", 30.0)
            .code("L-EC09FB9C")
            .fixed()
            .describe("The maximum number of tags for a single server."),
        quota("Imported server records per account", 25_000.0)
            .code("L-9031D934")
            .fixed()
            .describe("The maximum number of imported server records per account."),
        quota("Deletions of import records per day", 25_000.0)
            .code("L-D0845C33")
            .fixed(),
    ]
}
