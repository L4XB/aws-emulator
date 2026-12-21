// SPDX-License-Identifier: CC0-1.0

//! WHICH API a request is for: the host the CLIENT ADDRESSED, weighed against the api whose
//! records the request was delivered to.
//!
//! A REST API stage is located by the host of the request — the api's own default
//! `execute-api` endpoint ("clients can invoke your API with the default
//! `https://{api_id}.execute-api.{region}.amazonaws.com` endpoint",
//! `RestApi$disableExecuteApiEndpoint`) or a custom domain name a caller mapped to it, whose
//! statements say which api and stage each path reaches ([`super::custom_domain_arrival`]).
//! A request whose host names NEITHER reaches no api, and the endpoint answers it the refusal
//! it answers every request it serves nothing for: [`super::FORBIDDEN`], `403` with
//! `{"message":"Forbidden"}`.
//!
//! That question is separate from WHERE the request was delivered. A front door in front of an
//! origin — a CloudFront distribution over an api stage, this plane passing an HTTP
//! integration on — addresses the next hop in its own request target and may pass its client's
//! `Host` along with it, which is exactly what an origin request policy forwarding the viewer's
//! `Host` does. The delivery address is what the resolution reads
//! ([`super::Addressed::host`], RFC 9112's absolute-form rule), so a relayed request still
//! reaches the records of the api it was dialled at — and this is the gate those records are
//! then read behind, so a host naming another resource is not served as though the client had
//! addressed the api.
//!
//! A host this emulator's own front door answers for is not such a host. Nobody on the
//! machine this emulator runs on resolves an `execute-api` endpoint, so a client reaches this
//! process at an ADDRESS instead and names the api in the path ([`super::resolve`]'s path
//! addressings) — and an address names no service to that front door
//! ([`service_named_by_host`], its own reader). Such an address is the front door every api of
//! this account is addressed through, so a request stating one states nothing against the api
//! it resolved. What is weighed here is therefore a host that names something ELSE: another
//! api's endpoint, a custom domain name whose statements name another api, a host whose own
//! label names a service, or an address this emulator published for another service's resource
//! ([`super::answered_by_another_service`]).
//!
//! Nothing here writes: every reading is of records the control plane persisted.

use super::custom_domain_arrival::{addressed_record, arrival};
use super::{
    answered_by_another_service, api_id_of_host, endpoint_of_host, service_named_by_host, Addressed,
};
use crate::state::{
    ComAmazonawsApigatewayBackplanecontrolserviceState as ApiGatewayState, RestApiEntry,
};

/// Whether `api` is the api the host `addressed` STATED names — the module docs' own rule.
///
/// `true` for every request whose stated host IS the address it was delivered to, which is
/// every request a client sent on the wire: such a request named one host and reached the api
/// that host resolved to.
pub(super) fn names_this_api<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ApiGatewayState,
    addressed: &Addressed<'_>,
    api: &RestApiEntry,
) -> bool {
    let Some(stated) = addressed.stated_host else {
        // A request that named no host states nothing about which api it is for, and the
        // addressing it resolved by is all there is to go on.
        return true;
    };
    let stated = authority_only(stated);
    // The address the request was DELIVERED to. A request whose stated host is that same
    // address was relayed by nobody — or was relayed under the origin's own host, which is
    // what a behaviour that drops the viewer's `Host` sends — so the resolution already
    // answered this question.
    if addressed
        .host
        .is_none_or(|delivered| authority_only(delivered).eq_ignore_ascii_case(stated))
    {
        return true;
    }
    // The api's OWN default `execute-api` endpoint, in every spelling of it: the host's first
    // label is this api's id, read case-insensitively as a DNS name is (RFC 4343).
    if api_id_of_host(stated).is_some_and(|named| named.eq_ignore_ascii_case(&api.id)) {
        return true;
    }
    // An interface VPC endpoint's own DNS name names the ENDPOINT a private api is reached
    // through rather than an api — the api travels in [`super::API_ID_HEADER`] — so such a
    // host names no other api either.
    if endpoint_of_host(stated).is_some() {
        return true;
    }
    // A CUSTOM DOMAIN NAME of this account: what one serves is decided by its own statements,
    // so the request is this api's exactly where the statement that answers this path names
    // this api.
    if addressed_record(store, stated).is_some() {
        return arrival(store, Some(stated), addressed.path, addressed.headers)
            .is_some_and(|arrived| arrived.api_id == api.id);
    }
    // Everything else: a host whose own label names a service, or an address published for
    // another service's resource, names something which is not this api — and an address this
    // emulator's front door places no service at is the front door its clients reach every api
    // through.
    names_this_emulators_front_door(engine, stated)
}

/// Whether `stated` is an address of this emulator's OWN front door: the front door places no
/// service at it ([`service_named_by_host`], which answers `None` for a loopback host and an IP
/// literal), it is no `execute-api` endpoint of some other api, and nothing published it for
/// another service's resource.
fn names_this_emulators_front_door<Eng: Send + Sync + 'static>(
    engine: &Eng,
    stated: &str,
) -> bool {
    api_id_of_host(stated).is_none()
        && service_named_by_host(stated).is_none()
        && !answered_by_another_service(engine, Some(stated))
}

/// `host` with any userinfo removed, which a `Host` field excludes and an authority may carry:
/// the two readings of one request then compare as the address they name.
fn authority_only(host: &str) -> &str {
    host.rsplit('@').next().unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a host the client stated names the api exactly where it is that api's own
    /// `execute-api` endpoint, the address the request was delivered to, or a host nothing of
    /// this emulator answers for.
    ///
    /// The rows span what the rule generalises over for the readings that need no store: the
    /// host being the delivered address (the ordinary request), the api's own endpoint in the
    /// spellings the plane serves (plain, a variant endpoint label, another case, a port), an
    /// interface endpoint's own DNS name, an address of this emulator's own front door,
    /// another api's endpoint, and a host whose own label names a service.
    #[test]
    fn the_stated_host_names_the_api_only_where_it_is_an_endpoint_of_it() {
        let api_id = "abcdef1234";
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the address the request was delivered to",
                "127.0.0.1:9297",
                "127.0.0.1:9297",
                true,
            ),
            (
                "the same address written with userinfo in the target",
                "operator:secret@127.0.0.1:9297",
                "127.0.0.1:9297",
                true,
            ),
            (
                "the api's own execute-api host",
                "127.0.0.1:9297",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                true,
            ),
            (
                "the api's own host under an endpoint variant label",
                "127.0.0.1:9297",
                "abcdef1234.execute-api-fips.us-east-1.amazonaws.com",
                true,
            ),
            (
                "the api's own host in another case, as a DNS name compares",
                "127.0.0.1:9297",
                "ABCDEF1234.execute-api.US-EAST-1.amazonaws.com",
                true,
            ),
            (
                "the api's own host on an explicit port",
                "127.0.0.1:9297",
                "abcdef1234.execute-api.us-east-1.amazonaws.com:8443",
                true,
            ),
            (
                "an interface VPC endpoint's own DNS name",
                "127.0.0.1:9297",
                "vpce-0123456789abcdef0.execute-api.us-east-1.vpce.amazonaws.com",
                true,
            ),
            (
                "an address of this emulator's own front door",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                "127.0.0.1:9297",
                true,
            ),
            (
                "the loopback name this emulator is also reached by",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                "localhost:9297",
                true,
            ),
            (
                "a host whose own label names a service",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                "front.example.test",
                false,
            ),
            (
                "another api's execute-api host",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                "zzzz999999.execute-api.us-east-1.amazonaws.com",
                false,
            ),
            (
                "another service's own endpoint host",
                "abcdef1234.execute-api.us-east-1.amazonaws.com",
                "cloudfront.amazonaws.com",
                false,
            ),
        ];
        let engine = ::engine::InMemoryEngine::new();
        let store = ApiGatewayState::default();
        let api = RestApiEntry {
            id: api_id.to_string(),
            ..RestApiEntry::default()
        };
        for (case, delivered, stated, expected) in rows {
            let headers = ::smithy_server_runtime::http::HeaderMap::new();
            let addressed = Addressed {
                host: Some(delivered),
                stated_host: Some(stated),
                path: "/live/items",
                api_id_header: None,
                delivered_through: None,
                headers: &headers,
                arrival: None,
            };
            let answered = names_this_api(&engine, &store, &addressed, &api);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected the stated host {stated:?} delivered at \
                 {delivered:?} to name the api {expected}, got {answered}"
            );
        }
    }

    /// RULE, the half that reads the account's records: an address this emulator PUBLISHED for
    /// another service's resource — a CloudFront distribution's own edge address, which is what
    /// a behaviour forwarding the viewer's `Host` sends an origin — names no api, while an
    /// address this service published is this plane's own.
    #[test]
    fn a_published_address_of_another_service_names_no_api() {
        let engine = ::engine::InMemoryEngine::new();
        let published = ::service_common::published_data_planes::PublishedPlanes::of(&engine)
            .expect("the engine vends the published-address records");
        published.publish("127.0.0.1:41887", "cloudfront");
        published.publish("127.0.0.1:41888", crate::ROUTE_KEY);
        let store = ApiGatewayState::default();
        let api = RestApiEntry {
            id: "abcdef1234".to_string(),
            ..RestApiEntry::default()
        };
        let rows: &[(&str, &str, bool)] = &[
            (
                "another service's published edge address",
                "127.0.0.1:41887",
                false,
            ),
            (
                "an address this service published for one of its own records",
                "127.0.0.1:41888",
                true,
            ),
            (
                "an address nothing published",
                "127.0.0.1:41889",
                true,
            ),
        ];
        for (case, stated, expected) in rows {
            let headers = ::smithy_server_runtime::http::HeaderMap::new();
            let addressed = Addressed {
                host: Some("abcdef1234.execute-api.us-east-1.amazonaws.com"),
                stated_host: Some(stated),
                path: "/live/items",
                api_id_header: None,
                delivered_through: None,
                headers: &headers,
                arrival: None,
            };
            let answered = names_this_api(&engine, &store, &addressed, &api);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected the stated host {stated:?} to name the api \
                 {expected}, got {answered}"
            );
        }
    }
}
