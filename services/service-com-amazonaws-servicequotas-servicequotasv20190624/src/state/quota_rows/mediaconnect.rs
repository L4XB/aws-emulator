// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaConnect's published default-quota catalog.

use super::*;

/// The sentence AWS Elemental MediaConnect words a published REGION plane with, for a row
/// whose own sentence no source available here states.
///
/// SOURCE for the class: the three sentences the recorded default-quota listing of this
/// service code states in this form — the router network interfaces, the standard-type
/// destination endpoints and the router-type MediaLive channel inputs of a Region — which all
/// word the quota as the maximum number of the plane that can be CREATED in the Region, close
/// it without a full stop, and spell the plane in the lower-cased, spaced form of its own name
/// except where that form carries a product name. That is the form a row worded from this class
/// takes.
///
/// Such a sentence is a choice of this catalog rather than a published fact (see the module
/// header of [`super`]), so it is marked at every row that carries it and replaced the moment
/// that row's own sentence can be sourced.
fn region_plane_sentence(counted: &str) -> String {
    format!("The maximum number of {counted} that you can create in an AWS region")
}

/// AWS Elemental MediaConnect's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediaconnect` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the sentence it is described by.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn mediaconnect_quotas() -> Vec<QuotaRow> {
    vec![
        // The flows of the account, which the recorded listing publishes as adjustable, with
        // the sentence it states under this code: this plane is worded by the Region each flow
        // is created in.
        quota("Flows", 20.0)
            .code("L-A99016A8")
            .describe("The maximum number of flows that you can create in each AWS Region."),
        // Two planes this service names as one word apiece, each at the limit the recorded
        // listing states for its own code and with the sentence it states under that code: the
        // router network interfaces, and the standard-type destination endpoints.
        quota("RouterNetworkInterfaces", 10.0)
            .code("L-6C50CD26")
            .describe(&region_plane_sentence("router network interfaces")),
        quota("StandardTypeDestinationEndpoints", 1000.0)
            .code("L-1D9B2049")
            .describe(&region_plane_sentence(
                "standard type destination endpoints",
            )),
        // The MediaLive channel inputs of the router type, and the router outputs: two further
        // one-word planes of the ROUTER surface, each at the limit the recorded listing states
        // for its own code and the first of them published as adjustable. The channel-input row
        // carries the sentence that listing states under its code, which words the plane as the
        // channel inputs OF THE ROUTER TYPE rather than in the order the quota's own name runs.
        // UNSOURCED MEMBER: the router-output row's own sentence is stated by no source
        // available here, so it carries the sentence of its own class
        // ([`region_plane_sentence`]).
        quota("MediaConnectRouterTypeMediaLiveChannelInputs", 50.0)
            .code("L-25EA13F4")
            .describe(&region_plane_sentence(
                "MediaLive channel inputs of type MediaConnect router",
            )),
        quota("RouterOutputs", 20.0)
            .code("L-58DF4801")
            .describe(&region_plane_sentence("router outputs")),
        // The router inputs and the standard-type SOURCE endpoints: the two further one-word
        // planes of the ROUTER and SOURCE surfaces the recorded listing names, each at the limit
        // that listing states for its own code and each published as adjustable.
        // UNSOURCED MEMBER: neither row's own sentence is stated by any source available here,
        // so each carries the sentence of its own class.
        quota("RouterInputs", 20.0)
            .code("L-77138741")
            .describe(&region_plane_sentence("router inputs")),
        quota("StandardTypeSourceEndpoints", 1000.0)
            .code("L-FC90A5C2")
            .describe(&region_plane_sentence("standard type source endpoints")),
        // The bridges ONE GATEWAY may have, which the recorded listing publishes under THIS
        // code at 40 with the sentence it states for the plane: a count on one gateway rather
        // than on the account's Region, so it is not worded in this service's region-plane
        // voice. That listing publishes the code as NOT adjustable.
        quota("Bridges", 40.0)
            .code("L-075679EF")
            .fixed()
            .describe("The maximum number of bridges that a gateway can have."),
        // The entitlements of the account, which the recorded listing publishes as NOT
        // adjustable: an entitlement is granted to another account rather than provisioned, so
        // no increase can be requested for it. It is counted on ONE flow, like the output plane
        // below it, and each carries the sentence that listing states under its own code — the
        // entitlements a flow may GRANT, and the outputs a flow may HAVE.
        quota("Entitlements", 50.0)
            .code("L-F1F62F5D")
            .fixed()
            .describe("The maximum number of entitlements that you can grant on a flow."),
        // The outputs of ONE flow, the plane the recorded listing names under this code, at the
        // limit that listing states for it and published as NOT adjustable like the per-flow
        // plane above.
        // UNSOURCED MEMBER: that listing states this row's sentence but not the exact wording of
        // its name, so the row carries the one-word form this service names its other per-flow
        // plane with.
        quota("Outputs", 50.0)
            .code("L-CB77E87E")
            .fixed()
            .describe("The maximum number of outputs that a flow can have."),
    ]
}
