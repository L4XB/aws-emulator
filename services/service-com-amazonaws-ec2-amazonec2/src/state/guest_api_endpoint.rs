// SPDX-License-Identifier: CC0-1.0

//! The AWS API ENDPOINT one instance's guest reaches, and what this service answers a request
//! made to it from inside that guest.
//!
//! # Why a guest needs this
//!
//! A machine in a VPC with egress talks to the API of the Region it is in: that is how an agent
//! inside it reports itself, how a workload signs its calls, and how a script checks the
//! service's own clock against the machine's — the `Date` header of any API response is the
//! service's clock, which is the one reading a client has of it. A guest whose HTTP client
//! answers nothing for that host cannot reach the API at all, so nothing a workload inside a
//! machine does with AWS is observable from inside it.
//!
//! # What is real here
//!
//! THIS EMULATOR is the service those hosts name: the endpoint identity Amazon Web Services
//! publishes for each Region of this service ([`super::region_endpoint`], the value
//! `DescribeRegions`'s `endpoint` filter is written against) and the ADDRESS this emulator is
//! served at ([`super::ComAmazonawsEc2Amazonec2State::emulator_api_endpoint`], recorded from the
//! requests it answers) both address this service's API — so a request a guest's client makes to
//! one of them is a request to the API served by this very process, and it is answered here
//! rather than being reported as a host nothing resolves.
//!
//! What it is answered WITH is what this service answers a request carrying no credentials: the
//! API verifies every request's signature, and a request that presents none is refused
//! `AuthFailure` with this service's one sentence for a request whose credentials it will not
//! validate ([`super::AUTH_FAILURE`], [`super::REGION_NOT_ENABLED_MESSAGE`]) — rendered through
//! the framework's own ec2Query error envelope, the same one every pre-dispatch refusal of this
//! service is rendered through, rather than by a second envelope written here. Like every
//! response of this emulator it carries the instant it was answered at, which is the one clock
//! this emulator reads ([`super::guest_clock`]).
//!
//! That UNSIGNED request is the whole of what this leg models, and it is the request a guest's
//! transfer client makes: that client signs nothing, so there is no signature for anything here
//! to verify and the refusal above is the answer whatever else the invocation carries. A program
//! inside a guest that CALLS the API rather than reading its clock does so as the machine's own
//! role, through the client that signs ([`super::guest_aws_cli`]).

use super::guest_services::GuestHttpResponse;

/// The status this service answers `AuthFailure` with, which is the status its own handlers and
/// its request-dispatch gates answer that refusal with
/// ([`crate::scaffolded::Scaffolded::auth_failure`], whose contract states it).
const AUTH_FAILURE_STATUS: u16 = 400;

/// The media type a response of this service carries, which is the one its envelope stamps on
/// every answer it writes (`crate::service`'s `RESPONSE_CONTENT_TYPE`).
const RESPONSE_MEDIA_TYPE: &str = "text/xml;charset=UTF-8";

/// The sentence this service answers a request whose credentials it will not validate with.
///
/// The one text it has for that class: its own doc states it is "the sentence EC2 answers
/// whenever it will not validate the credentials a request was signed with", so the refusal a
/// guest's unsigned request gets and the one the Region gate answers are worded once.
const UNVALIDATED_CREDENTIALS: &str = super::REGION_NOT_ENABLED_MESSAGE;

/// Whether `host` names the endpoint THIS service's API is served at.
///
/// The identity Amazon Web Services publishes for a Region of this service is what is read
/// (`ec2.<region>.<partition suffix>`, [`super::region_endpoint`], the value
/// `DescribeRegions`'s `endpoint` filter is written against), beside the global name of the
/// service's endpoint, which a client that names no Region uses. The ADDRESS this emulator is
/// actually served at is the other half of the same question and is matched where that address
/// is held ([`super::guest_network_paths::GuestNetworkView::addresses_the_api`]), because only
/// the store knows it.
///
/// Every other host is not this service's to answer — a name in a zone this service's endpoint
/// is not published in among them: a request to one is left to the leg of the guest's client
/// that reports an address nothing of the guest resolves.
#[must_use]
pub fn is_api_endpoint_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let mut labels = host.split('.');
    if labels.next() != Some(super::EC2_ENDPOINT_PREFIX) {
        return false;
    }
    let rest: Vec<&str> = labels.collect();
    // `ec2.amazonaws.com` — the service's own global endpoint name, under the partition suffix.
    if rest.join(".") == super::COMMERCIAL_DNS_SUFFIX {
        return true;
    }
    let Some(region) = rest.first() else {
        return false;
    };
    // The published identity of that Region's endpoint, which carries the DNS suffix of the
    // Region's own partition — so a host under any other zone is not that endpoint's name.
    super::region_name_is_well_formed(region) && host == super::region_endpoint(region)
}

/// Record the `host:port` THIS EMULATOR is served at on this service's own store
/// ([`super::ComAmazonawsEc2Amazonec2State::emulator_endpoint`]), which the service does for
/// every request it serves.
///
/// It is the address a request REACHED this emulator at, falling back to the base this
/// emulator publishes for its own endpoint — both read through the tree's one reading of those
/// two questions (`::service_common::data_plane_addressing`), so this service states no second
/// rule for which address is its own.
///
/// Recorded on the store because a guest's own program is performed when the CLOCK brings a
/// machine up, with no request of its own to read an endpoint off: the address is a fact of the
/// endpoint this service is reached at rather than of any one request, so the latest one stands
/// and a store already holding it is left untouched.
pub fn record_emulator_endpoint_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) {
    use ::service_common::data_plane_addressing as addressing;

    let authority = addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .unwrap_or_else(|| addressing::emulator_endpoint_authority(ctx));
    if authority.is_empty() {
        return;
    }
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let mut store = state.lock();
    if store.emulator_endpoint.as_deref() != Some(authority.as_str()) {
        store.emulator_endpoint = Some(authority);
    }
}

/// The ADDRESS this emulator is served at, as this store last recorded it
/// ([`record_emulator_endpoint_of`]) — the address the API of this account's Region is reached
/// at, and so the address a program inside a guest addresses that API by.
///
/// `None` until this service has served a request, where no such address is known yet.
impl super::ComAmazonawsEc2Amazonec2State {
    /// See the documentation above.
    #[must_use]
    pub fn emulator_api_endpoint(&self) -> Option<&str> {
        self.emulator_endpoint.as_deref()
    }
}

/// The response this service's API answers a request that presents NO credentials with — the
/// request a guest's transfer client makes, which signs nothing (see the module docs on what this
/// leg models and what it does not).
///
/// The code and the sentence are this service's own and the envelope is the protocol's, written
/// through the framework's ec2Query error body so this refusal is shaped exactly like every
/// other refusal of this service ([`::aws_smithy_schema_server::query_error_body`]).
#[must_use]
pub fn api_response() -> GuestHttpResponse {
    GuestHttpResponse {
        status: AUTH_FAILURE_STATUS,
        content_type: Some(RESPONSE_MEDIA_TYPE.to_string()),
        body: ::aws_smithy_schema_server::query_error_body(
            true,
            super::AUTH_FAILURE,
            UNVALIDATED_CREDENTIALS,
        )
        .into_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the hosts this service's API is served at are the ones a guest's request is
    /// answered at, and no other host is.
    #[test]
    fn the_api_endpoint_hosts_are_the_ones_this_service_is_served_at() {
        // (case, the host a request named, whether this service answers it)
        let rows: [(&str, &str, bool); 10] = [
            (
                "the published identity of a Region's endpoint",
                "ec2.us-west-2.amazonaws.com",
                true,
            ),
            (
                "the same, in another partition",
                "ec2.cn-north-1.amazonaws.com.cn",
                true,
            ),
            (
                "the service's global endpoint name",
                "ec2.amazonaws.com",
                true,
            ),
            (
                "the same, written with a trailing root label",
                "ec2.us-east-1.amazonaws.com.",
                true,
            ),
            (
                "the same, in capitals, as a client may write a host",
                "EC2.US-EAST-1.AMAZONAWS.COM",
                true,
            ),
            (
                "another service's endpoint",
                "sts.us-west-2.amazonaws.com",
                false,
            ),
            (
                "a name in a zone this service's endpoint is not published in",
                "ec2.us-east-1.not-this-emulator.example",
                false,
            ),
            (
                "a Region's endpoint under the WRONG partition's suffix",
                "ec2.us-east-1.amazonaws.com.cn",
                false,
            ),
            ("a machine's own loopback", "127.0.0.1", false),
            (
                "a host whose middle label is no Region code",
                "ec2.not a region.amazonaws.com",
                false,
            ),
        ];
        for (case, host, answered) in rows {
            assert_eq!(
                is_api_endpoint_host(host),
                answered,
                "case {case:?}: expected is_api_endpoint_host({host:?}) == {answered}"
            );
        }
        // ... and the address of the machine's OWN metadata service is not this service's API
        // either: it is answered by the metadata client of that guest
        // ([`super::super::guest_metadata`]), which is why the address is taken from the one
        // place this workspace holds it rather than written again here.
        let metadata = ::service_common::instance_metadata_service::metadata_address();
        assert!(
            !is_api_endpoint_host(&metadata),
            "the metadata service's own address is not this service's API endpoint, got \
             {metadata:?} claimed"
        );
    }

    /// RULE: the response is this service's own refusal for a request presenting no credentials
    /// — its code, its sentence and its envelope.
    #[test]
    fn the_response_is_this_service_s_refusal_for_an_unsigned_request() {
        let answered = api_response();
        assert_eq!(
            answered.status, AUTH_FAILURE_STATUS,
            "expected the status this service answers that refusal with, got {answered:?}"
        );
        let body = String::from_utf8_lossy(&answered.body).into_owned();
        for wanted in [
            super::super::AUTH_FAILURE,
            UNVALIDATED_CREDENTIALS,
            "<Response><Errors><Error>",
        ] {
            assert!(
                body.contains(wanted),
                "expected {wanted:?} in the refusal document, got {body:?}"
            );
        }
        assert_eq!(
            answered.content_type.as_deref(),
            Some(RESPONSE_MEDIA_TYPE),
            "expected the media type this service's answers carry, got {answered:?}"
        );
    }
}
