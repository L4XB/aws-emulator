// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 query API reached by a client that names NO service at all, driven through
//! the WHOLE assembled emulator with request authentication ON.
//!
//! RULE: a request whose resolved routing key names no service — it carries no SigV4 credential
//! scope, no `X-Amz-Target`, and reaches the emulator on a loopback ADDRESS, which names
//! nothing — is served by the service whose own API the request's form-encoded body states: its
//! `Action` with the `Version` that says which API publishes it, and, for an action more than one
//! emulated query API publishes with no version stated, the shared catalog of those names
//! (`service_common::query_wire_form`). Exactly one claimant of the shared form keeps any one
//! request, and a refusal of such a request is stated in THAT API's own error document — never in
//! the router's cross-service JSON envelope.
//!
//! Why this suite lives here rather than in either service's crate: every per-service suite
//! builds a router holding its OWN service alone, where a request nobody claims and a request a
//! PEER claims look alike — nothing else is mounted to claim it. On the assembled emulator an
//! unsigned EC2 query request was claimed by three wire-form peers at once and answered
//! `500 AmbiguousService` as `application/x-amz-json-1.1`: a document an EC2 client's XML parser
//! cannot read at all, under a status its retry path retries forever. Only the assembled router
//! shows that, so only the assembled router can pin it — and the same goes for an action two of
//! those APIs both publish, where each service's own reading has to leave exactly one claimant.
//!
//! What this suite does NOT read, because the crates that own the APIs already do: the words of
//! EC2's own refusal of a credential-less call and the parameters a presigned call of it carries
//! (`services/service-com-amazonaws-ec2-amazonec2/tests/all/unsigned_and_presigned_query_requests.rs`),
//! and which requests of the shared form Amazon ElastiCache serves
//! (`services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/shared_query_wire_form.rs`).
//!
//! The request plumbing is `zz_sdb_probe.rs`; the rows below are the rule.

use crate::query_wire::opt_element;
use crate::zz_sdb_probe::{emulator_verifying, on_a_sized_thread, query, Addressed, Answer};

/// The router's own refusals: nobody claimed the request, and several did. No case below may be
/// answered either one.
const UNKNOWN_SERVICE: &str = "UnknownService";
const AMBIGUOUS_SERVICE: &str = "AmbiguousService";

/// The EC2 query API version, as every request of that API names it.
const EC2_API_VERSION: &str = "2016-11-15";

/// Amazon ElastiCache's own query API version — a peer that claims the same wire form and
/// publishes four action names EC2 publishes too (`DescribeSnapshots` is one), so its version is
/// what tells one API's request from the other's.
const ELASTICACHE_API_VERSION: &str = "2015-02-02";

/// The code and the sentence EC2 states for a call that presents no credential at all.
const MISSING_PARAMETER: &str = "MissingParameter";
const MISSING_CREDENTIAL_SENTENCE: &str = "The request must contain the parameter AWSAccessKeyId";

/// The element every error document of EC2's API opens with, and the one every awsQuery peer's
/// opens with: which API answered a refusal is visible in the envelope itself.
const EC2_ERROR_ENVELOPE: &str = "<Response><Errors><Error>";
const AWS_QUERY_ERROR_ENVELOPE: &str = "<ErrorResponse>";

/// Assert the router itself answered neither of its cross-service refusals: exactly one service
/// claimed and served the request.
fn assert_one_service_served(case: &str, answer: &Answer) {
    for router_refusal in [UNKNOWN_SERVICE, AMBIGUOUS_SERVICE] {
        assert!(
            !answer.body.contains(router_refusal),
            "case {case:?}: exactly one service must claim and serve it, got {answer:?}"
        );
    }
}

/// An unattributed query request reaches the API its own parameters state: EC2 for its own
/// actions and for a shared action its version or the catalog attributes to it, and the peer for
/// the peer's.
#[test]
fn an_unattributed_query_request_reaches_the_api_its_own_parameters_name() {
    on_a_sized_thread("ec2-unattributed-query-claim", || {
        let (router, runtime) = emulator_verifying();

        /// One row: the parameters an unattributed request states, and the API that must answer
        /// it.
        struct Row {
            case: &'static str,
            parameters: Vec<(&'static str, &'static str)>,
            /// Whether EC2 is the API that must answer, which its own error document shows.
            answered_by_ec2: bool,
        }
        let rows: Vec<Row> = vec![
            Row {
                case: "an EC2 action under EC2's version",
                parameters: vec![
                    ("Action", "DescribeSecurityGroups"),
                    ("Version", EC2_API_VERSION),
                ],
                answered_by_ec2: true,
            },
            Row {
                case: "another EC2 action, so the answer is the front door's and not one \
                       handler's",
                parameters: vec![("Action", "DescribeKeyPairs"), ("Version", EC2_API_VERSION)],
                answered_by_ec2: true,
            },
            Row {
                case: "a third EC2 action",
                parameters: vec![("Action", "DescribeVpcs"), ("Version", EC2_API_VERSION)],
                answered_by_ec2: true,
            },
            Row {
                case: "an EC2 action with no version at all, which only EC2 publishes",
                parameters: vec![("Action", "DescribeSecurityGroups")],
                answered_by_ec2: true,
            },
            Row {
                case: "an action BOTH APIs publish, under EC2's own version",
                parameters: vec![("Action", "DescribeSnapshots"), ("Version", EC2_API_VERSION)],
                answered_by_ec2: true,
            },
            Row {
                case: "an action BOTH APIs publish with NO version, which the shared catalog \
                       attributes to EC2",
                parameters: vec![("Action", "DescribeSnapshots")],
                answered_by_ec2: true,
            },
            Row {
                case: "a mutation both APIs publish, under EC2's own version",
                parameters: vec![("Action", "CreateSnapshot"), ("Version", EC2_API_VERSION)],
                answered_by_ec2: true,
            },
            Row {
                case: "an action BOTH APIs publish, under the PEER's own version",
                parameters: vec![
                    ("Action", "DescribeSnapshots"),
                    ("Version", ELASTICACHE_API_VERSION),
                ],
                answered_by_ec2: false,
            },
            Row {
                case: "an action only the PEER publishes, under its own version",
                parameters: vec![
                    ("Action", "DescribeCacheClusters"),
                    ("Version", ELASTICACHE_API_VERSION),
                ],
                answered_by_ec2: false,
            },
            Row {
                case: "an action only the PEER publishes, with no version at all",
                parameters: vec![("Action", "DescribeCacheClusters")],
                answered_by_ec2: false,
            },
        ];

        for row in &rows {
            let case = row.case;
            let answer = query(&router, &runtime, Addressed::Nothing, &row.parameters);
            assert_one_service_served(case, &answer);
            if row.answered_by_ec2 {
                // EC2's own front door: the credential-less refusal it states, in its own error
                // document. Every row is credential-less, so no row reaches a handler and no
                // row writes anything.
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected EC2's own HTTP 400 for a credential-less call, got \
                     {answer:?}"
                );
                assert!(
                    answer.body.contains(EC2_ERROR_ENVELOPE),
                    "case {case:?}: expected EC2's own error document, got {answer:?}"
                );
                assert_eq!(
                    opt_element(&answer.body, "Code").as_deref(),
                    Some(MISSING_PARAMETER),
                    "case {case:?}: expected EC2's own code, got {answer:?}"
                );
                assert_eq!(
                    opt_element(&answer.body, "Message").as_deref(),
                    Some(MISSING_CREDENTIAL_SENTENCE),
                    "case {case:?}: expected EC2's own sentence, got {answer:?}"
                );
            } else {
                assert!(
                    !answer.body.contains(EC2_ERROR_ENVELOPE),
                    "case {case:?}: the request states the peer's API, so EC2 must not answer \
                     it, got {answer:?}"
                );
                assert!(
                    answer.body.contains(AWS_QUERY_ERROR_ENVELOPE),
                    "case {case:?}: expected the peer's own awsQuery error document, got \
                     {answer:?}"
                );
            }
        }
    });
}
