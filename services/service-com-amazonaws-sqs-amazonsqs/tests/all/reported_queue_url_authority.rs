// SPDX-License-Identifier: CC0-1.0

//! The AUTHORITY every queue url this service reports carries, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! RULE: a value this service hands a client to SEND BACK names an endpoint this emulator
//! ANSWERS on — the `host[:port]` the call reached it at, verbatim — and never a host composed
//! UNDER that address. A resolver answers the names this process is served under and not labels
//! prefixed to them, so `<anything>.<the served host>` resolves nowhere, however faithfully it is
//! shaped; a caller that addressed one of AWS's own hosts resolves those names itself and is
//! answered the service's own regional endpoint instead. The `/<accountId>/<QueueName>` path is
//! the only part that comes from the store, and it alone decides WHICH queue a url addresses, so
//! a client holding a url minted at any address still reaches its queue here.
//!
//! The rows span what the rule generalises over: the ADDRESS the request arrived on (the IPv4
//! loopback on an ephemeral port, the loopback NAME on another port, a bracketed IPv6 literal,
//! and AWS's own regional endpoints for two regions), the OPERATION the url is reported by
//! (`CreateQueue`, `GetQueueUrl` and `ListQueues`), and the REGION the call was made in.
//!
//! [`super::queue_url_endpoint_form`] pins the whole form — path, round trip and paging; this
//! suite pins the one property a published address has to have, over every address a client can
//! arrive on.

use serde_json::json;

use super::support::{account, emulator, host_in, ok_on_host, REGION};

/// One row: what the address is, and the `host[:port]` the request carries.
struct Arrival {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The `Host` the request arrives with.
    address: String,
    /// Whether the address is one of AWS's own published endpoints — the caller that resolves
    /// those names itself, and the one row answered the service's regional endpoint rather than
    /// the address it arrived on.
    aws_endpoint: bool,
}

/// The arrivals the table walks: every spelling of an address this emulator is reached at, and
/// AWS's own regional endpoints beside them.
fn arrivals(region: &str) -> Vec<Arrival> {
    vec![
        Arrival {
            case: "the IPv4 loopback address on an ephemeral port",
            address: "127.0.0.1:43517".to_string(),
            aws_endpoint: false,
        },
        Arrival {
            case: "the loopback name on another port",
            address: "localhost:9297".to_string(),
            aws_endpoint: false,
        },
        Arrival {
            case: "a bracketed IPv6 loopback literal",
            address: "[::1]:38199".to_string(),
            aws_endpoint: false,
        },
        Arrival {
            case: "this region's own AWS endpoint",
            address: host_in(region),
            aws_endpoint: true,
        },
        Arrival {
            case: "another region's AWS endpoint",
            address: host_in("eu-west-1"),
            aws_endpoint: true,
        },
    ]
}

/// The authority a call arriving on `arrival` must be answered with: the address itself, and
/// the service's own regional endpoint for a caller that addressed one of AWS's hosts.
fn answered_authority(region: &str, arrival: &Arrival) -> String {
    match arrival.aws_endpoint {
        true => host_in(region),
        false => arrival.address.clone(),
    }
}

/// The url the queue `name` must be reported at to a call arriving on `arrival`.
fn expected_url(region: &str, arrival: &Arrival, name: &str) -> String {
    format!(
        "https://{}/{}/{name}",
        answered_authority(region, arrival),
        account()
    )
}

/// RULE: every operation that hands a caller a queue url reports it on the endpoint the call
/// reached, whatever address that was and whichever region the call was made in.
#[tokio::test]
async fn every_reported_queue_url_names_the_endpoint_the_call_reached() {
    // Two regions, so no row can be satisfied by an authority keyed to one region label.
    for region in [REGION, "ap-southeast-2"] {
        let router = emulator();
        for (index, arrival) in arrivals(region).iter().enumerate() {
            let name = format!("url-authority-{index}");
            let case = format!("{} in {region}", arrival.case);
            let expected = expected_url(region, arrival, &name);

            // 1. The create mints the url on the endpoint it reached.
            let created = ok_on_host(
                &router,
                &arrival.address,
                region,
                "CreateQueue",
                json!({ "QueueName": &name }),
            )
            .await;
            assert_eq!(
                created["QueueUrl"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the create to report {expected:?}, got {created}"
            );

            // 2. The lookup of the same queue reports it at that endpoint too.
            let resolved = ok_on_host(
                &router,
                &arrival.address,
                region,
                "GetQueueUrl",
                json!({ "QueueName": &name }),
            )
            .await;
            assert_eq!(
                resolved["QueueUrl"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the lookup to report {expected:?}, got {resolved}"
            );

            // 3. And so does the listing, for every queue it reports.
            let listed = ok_on_host(
                &router,
                &arrival.address,
                region,
                "ListQueues",
                json!({}),
            )
            .await;
            let urls: Vec<String> = listed["QueueUrls"]
                .as_array()
                .map(|urls| {
                    urls.iter()
                        .map(|url| url.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                urls.contains(&expected),
                "case {case:?}: expected the listing to hold {expected:?}, got {urls:?}"
            );
            let prefix = format!("https://{}/", answered_authority(region, arrival));
            for url in &urls {
                assert!(
                    url.starts_with(&prefix),
                    "case {case:?}: every listed url is on the endpoint the call reached, got \
                     {url:?}"
                );
            }
        }
    }
}

/// RULE, read as the property that makes such a url usable: the authority a url reported to a
/// caller on an address of this emulator's own carries is THAT address and nothing composed under
/// it — no label of the service, the region or the resource is prefixed to the host, and no AWS
/// zone appears in it.
#[tokio::test]
async fn a_url_reported_on_this_emulators_own_address_composes_no_host_under_it() {
    let router = emulator();
    for (index, arrival) in arrivals(REGION)
        .iter()
        .filter(|arrival| !arrival.aws_endpoint)
        .enumerate()
    {
        let name = format!("url-authority-own-{index}");
        let case = format!("{} composed", arrival.case);
        let created = ok_on_host(
            &router,
            &arrival.address,
            REGION,
            "CreateQueue",
            json!({ "QueueName": &name }),
        )
        .await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
            .to_string();
        let authority = url
            .strip_prefix("https://")
            .and_then(|rest| rest.split_once('/'))
            .map(|(authority, _)| authority.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: expected an https url with a path, got {url:?}"));
        assert_eq!(
            authority, arrival.address,
            "case {case:?}: expected the address the call arrived on, got {authority:?}"
        );
        assert!(
            !url.contains("amazonaws.com"),
            "case {case:?}: a url answered on this emulator's own address names no AWS \
             endpoint, got {url:?}"
        );
        // The queue's own path, which is what resolves it, is the one part taken from the store.
        assert!(
            url.ends_with(&format!("/{}/{name}", account())),
            "case {case:?}: expected the queue's /<accountId>/<QueueName> path, got {url:?}"
        );
        // And the url a client was handed addresses its queue when it is sent back.
        let reported = ok_on_host(
            &router,
            &arrival.address,
            REGION,
            "GetQueueAttributes",
            json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
        )
        .await;
        assert_eq!(
            reported["Attributes"]["QueueArn"].as_str(),
            Some(format!("arn:aws:sqs:{REGION}:{}:{name}", account()).as_str()),
            "case {case:?}: the url a client is handed must address its queue, got {reported}"
        );
    }
}
