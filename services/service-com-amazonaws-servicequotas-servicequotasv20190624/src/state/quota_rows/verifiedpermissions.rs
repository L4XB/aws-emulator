// SPDX-License-Identifier: CC0-1.0

//! Amazon Verified Permissions' published default-quota catalog.

use super::*;

/// One Amazon Verified Permissions API REQUEST-RATE quota, named for the plane the rate is
/// counted on: the most requests to that one operation the service serves on that plane.
///
/// Verified Permissions publishes a rate quota for each of its API operations, and every
/// member of such a row but the operation's own name, the plane and the limit is the same
/// across the class: the `QuotaName` is the operation's name followed by the plane the
/// requests are counted on, the limit is counted in the countable `None` unit, and the
/// `Description` is that same count worded as a sentence, which names the plane WITHOUT the
/// Region the name states ([`verified_permissions_rate_description`]). Those are the
/// quota's PUBLISHED members, so one constructor fills them and two rows of the class cannot
/// drift apart.
///
/// `name_plane` is the plane as the row's own NAME publishes it and `sentence_plane` the
/// plane as its sentence does, empty where the sentence names none; the two constructors
/// below are the two planes this catalog's rows are published on, so a row names its plane
/// by picking one of them rather than by wording a plane here.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states carries the figure of its own plane, marked where it is built.
///
/// SOURCE: the recorded default-quota listing of `verifiedpermissions`, which states these
/// name forms, the sentence of the identity-source delete (`L-38A7DE67`) and of the
/// policy-store create (`L-3F1C6115`), and the own rate and
/// adjustability of the rows below. No window of this service's own is among the data
/// available here, so the rows publish none rather than one worded here.
fn verified_permissions_rate(
    api_name: &str,
    name_plane: &str,
    sentence_plane: &str,
    requests_per_second: f64,
) -> QuotaRow {
    quota(
        format!("{api_name} requests per second {name_plane}"),
        requests_per_second,
    )
    .describe(&verified_permissions_rate_description(
        api_name,
        sentence_plane,
    ))
}

/// The sentence Verified Permissions publishes for a row of its rate class: the operation
/// whose requests are counted, per second, and — for a row counted on a plane its sentence
/// names — the plane they are counted on.
///
/// SOURCE: the recorded default-quota listing of `verifiedpermissions`, which states exactly
/// this sentence for the identity-source delete (`L-38A7DE67`) — whose own NAME states the
/// Region beside the policy store while the sentence names the policy store alone, which is
/// why the plane is passed as that sentence words it rather than read off the row's name —
/// and states it with NO plane at all for the policy-store create (`L-3F1C6115`), whose own
/// name states the account. So a row counted for the account publishes the sentence with an
/// empty plane.
fn verified_permissions_rate_description(api_name: &str, sentence_plane: &str) -> String {
    let counted_on = if sentence_plane.is_empty() {
        String::new()
    } else {
        format!(" {sentence_plane}")
    };
    format!("The maximum number of {api_name} requests per second{counted_on}.")
}

/// One rate of the POLICY-STORE plane, as most of this catalog's rows are published: named
/// per Region per policy store and described per policy store.
fn verified_permissions_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    verified_permissions_rate(
        api_name,
        "per Region per policy store",
        "per policy store",
        requests_per_second,
    )
}

/// One rate of the ACCOUNT plane: the operations that are not served for one policy store
/// are counted for the account instead, which is the plane their own name states. The
/// published sentence of such a row names NO plane at all, which is the form the recorded
/// listing states for the policy-store create.
fn verified_permissions_account_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    verified_permissions_rate(api_name, "per Region per account", "", requests_per_second)
}

/// The requests per second Verified Permissions publishes the rate of a CONTROL-PLANE
/// operation at.
///
/// SOURCE: the recorded default-quota listing of `verifiedpermissions`, which states this
/// rate for every row of this catalog whose own figure it states but the two the catalog
/// states a figure of their own for — the policy-template create (`L-8D5CB09F`) and update
/// (`L-DC54B663`), the policy-store listing (`L-271BE7E8`) and the schema write
/// (`L-886D79EB`). It is the figure that class is published at rather than one row's own
/// limit, so a row whose own figure that evidence does not state carries it, marked where it
/// is built, and is replaced the moment its own figure can be sourced.
const VERIFIED_PERMISSIONS_REQUEST_RATE: f64 = 10.0;

/// Amazon Verified Permissions' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `verifiedpermissions` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// verifiedpermissions` reports, which is the "Quotas" page of the Amazon Verified
/// Permissions User Guide), and the recorded default-quota listing of that code for which
/// `QuotaCode` names which operation's rate, on which plane, and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — the service publishes
/// one rate row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn verified_permissions_quotas() -> Vec<QuotaRow> {
    vec![
        // The POLICY-STORE listing, published under the code the recorded listing states the
        // operation, the account plane its name states and its own rate of.
        verified_permissions_account_rate("ListPolicyStores", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-271BE7E8"),
        // The IDENTITY-SOURCE delete, the row of this catalog whose name, sentence and rate
        // the recorded listing states member for member.
        verified_permissions_request_rate("DeleteIdentitySource", 1.0).code("L-38A7DE67"),
        // The POLICY-STORE create, published under the code that listing states the
        // operation, the account plane its name states, the sentence that names no plane at
        // all, its own rate and its adjustability of — one of the rows this service publishes
        // as a hard limit.
        verified_permissions_account_rate("CreatePolicyStore", 1.0)
            .code("L-3F1C6115")
            .fixed(),
        // The AUTHORIZATION decision, the busiest plane of this service, published under the
        // code that listing states the operation, the policy-store plane and its own rate of.
        verified_permissions_request_rate("IsAuthorized", 200.0).code("L-771544C7"),
        // The SCHEMA write, published under the code that listing states the operation, the
        // policy-store plane and its own rate of.
        verified_permissions_request_rate("PutSchema", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-886D79EB"),
        // The POLICY-TEMPLATE create, published under the code that listing states the
        // operation, its own rate and its adjustability of.
        verified_permissions_request_rate("CreatePolicyTemplate", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-8D5CB09F"),
        // The POLICY TEMPLATES of one policy store, the one COUNTED plane of this catalog:
        // published under the code the recorded listing states the plane and its own limit of,
        // through the catalog's shared counted-plane class ([`counted_plane`]), which words the
        // sentence and leaves out the window and the usage series this service's rows carry
        // neither of.
        counted_plane(
            "Policy templates per policy store",
            "policy templates per policy store",
            40.0,
        )
        .code("L-97BDA0CF"),
        // The policy-store ALIAS read, published under the code that listing states the
        // operation and the policy-store plane of. That listing states no figure of its own
        // for the row, so it carries the rate of the policy-store operations whose figure it
        // does state ([`VERIFIED_PERMISSIONS_REQUEST_RATE`]) rather than a number chosen here, and
        // is replaced the moment this code's own figure can be sourced.
        verified_permissions_request_rate("GetPolicyStoreAlias", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-B45950D5"),
        // The single POLICY read, published under the code the recorded listing states the
        // operation, the policy-store plane its name states, the sentence that names that
        // plane, its adjustability and its own rate of.
        verified_permissions_request_rate("GetPolicy", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-C9736881"),
        // The POLICY-TEMPLATE update, the second row of that plane, published at the rate
        // the recorded listing states for it.
        verified_permissions_request_rate("UpdatePolicyTemplate", VERIFIED_PERMISSIONS_REQUEST_RATE)
            .code("L-DC54B663"),
    ]
}
