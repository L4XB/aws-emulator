// SPDX-License-Identifier: CC0-1.0

//! The `cassandra` signing-name split, on the PRODUCTION router.
//!
//! Amazon Keyspaces (`KeyspacesService.<Op>`, endpoint `cassandra.<region>.…`) and
//! KeyspacesStreams (`KeyspacesStreams.<Op>`, endpoint `cassandra-streams.<region>.…`)
//! share one SigV4 signing name, so the signing name alone cannot say which service a
//! signed request is for — and a request that TWO services claim is answered by
//! NEITHER: the router refuses an ambiguous claim with a 500, while one NO service
//! claims is answered 404. Every signed AWS SDK request reaches this emulator through
//! `build_router`, with every other service mounted beside these two, so this suite pins
//! the claim where it actually has to hold: on the assembled router.
//!
//! The rows span both services' own traffic — the control plane's create, a read of a
//! table nothing holds, a read of what that create stored, and the streams consumer
//! surface — so the claim is asserted for each service of the pair rather than for one of
//! them, and each row's answer is the OWNING service's own (the status it answers that
//! operation with, and a body no other service's model could produce).
//!
//! The split's other rules (each service's own target, a request signed for a third
//! service, and the target-before-host precedence) are covered over a two-service
//! router in
//! `services/service-com-amazonaws-keyspacesstreams-keyspacesstreams/tests/all/signing_name_routing.rs`,
//! which needs no full assembly.
//!
//! Assembling the router costs stack, so the cases run on an explicitly sized thread,
//! exactly as `boot_serve` does — one assembly for every row, because the rows share the
//! estate the first of them creates.

use aws_emulator_router::{build_router, InMemoryEngine};
use std::sync::Arc;

/// Stack for assembling the router, matching `boot_serve`'s.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// A SigV4 `Authorization` header whose credential scope names `cassandra` — what an
/// AWS SDK sends for BOTH of these services, and the signal that makes the signing
/// name ambiguous. Signature verification is off in this test process, so only the
/// credential scope matters here.
const CASSANDRA_SIGV4: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/cassandra/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// A signed request for either of the two services that share the `cassandra` signing
/// name is claimed by exactly ONE of the services the production router mounts — the one
/// its `X-Amz-Target` names — which answers it out of its own store.
#[test]
fn a_signed_request_of_either_service_reaches_that_service_on_the_assembled_router() {
    // Each row: what it is, the `X-Amz-Target` it carries, its body, the status the
    // OWNING service answers with (`None` where pinning one would pin an operation's own
    // behaviour rather than the routing this suite is about), and a fragment only that
    // service's answer carries.
    type Row = (&'static str, &'static str, &'static [u8], Option<u16>, Option<&'static str>);
    let rows: &[Row] = &[
        (
            "the keyspaces control plane",
            "KeyspacesService.CreateKeyspace",
            br#"{"keyspaceName":"routing_probe"}"#,
            Some(200),
            Some("\"resourceArn\""),
        ),
        (
            // Keyspaces answers every client-side exception on its awsJson1_0 wire with
            // the protocol's own 400 — the error TYPE in the body is what names the
            // failure — so this row's 400 is the OWNING service answering a modelled
            // `ResourceNotFoundException` rather than a routing failure.
            "a keyspaces operation that reads a table nothing holds",
            "KeyspacesService.GetTable",
            br#"{"keyspaceName":"routing_probe","tableName":"absent"}"#,
            Some(400),
            Some("ResourceNotFoundException"),
        ),
        (
            "a keyspaces operation that reads the keyspace the first row created",
            "KeyspacesService.ListTables",
            br#"{"keyspaceName":"routing_probe"}"#,
            Some(200),
            None,
        ),
        (
            "the streams consumer surface",
            "KeyspacesStreams.ListStreams",
            b"{}",
            Some(200),
            Some("\"streams\""),
        ),
    ];

    let answers: Vec<(u16, String)> = std::thread::Builder::new()
        .name("keyspaces-routing".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(move || {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let router = build_router(engine);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build a runtime");
            rows.iter()
                .map(|(_, target, body, _, _)| {
                    let request = http::Request::builder()
                        .method("POST")
                        .uri("https://localhost/")
                        .header("authorization", CASSANDRA_SIGV4)
                        .header("content-type", "application/x-amz-json-1.0")
                        .header("x-amz-target", *target)
                        .body(bytes::Bytes::copy_from_slice(body))
                        .expect("build the request");
                    let response = runtime.block_on(router.dispatch(request));
                    (
                        response.status().as_u16(),
                        String::from_utf8_lossy(response.body()).to_string(),
                    )
                })
                .collect()
        })
        .expect("spawn the routing thread")
        .join()
        .expect("the routing thread must not panic");

    for ((case, target, _, expected_status, fragment), (status, body)) in rows.iter().zip(&answers)
    {
        assert_ne!(
            *status, 500,
            "case {case:?} ({target}): the request was claimed by BOTH services \
             (AmbiguousService), got {status} {body}"
        );
        assert_ne!(
            *status, 404,
            "case {case:?} ({target}): the request was claimed by NEITHER service \
             (UnknownService), got {status} {body}"
        );
        assert!(
            !body.contains("AmbiguousService") && !body.contains("UnknownService"),
            "case {case:?} ({target}): routing failed, got {status} {body}"
        );
        if let Some(expected_status) = expected_status {
            assert_eq!(
                status, expected_status,
                "case {case:?} ({target}): the owning service must answer HTTP \
                 {expected_status}, got {status} {body}"
            );
        }
        if let Some(fragment) = fragment {
            assert!(
                body.contains(fragment),
                "case {case:?} ({target}): only the owning service answers with \
                 {fragment:?}, got {status} {body}"
            );
        }
    }
}
