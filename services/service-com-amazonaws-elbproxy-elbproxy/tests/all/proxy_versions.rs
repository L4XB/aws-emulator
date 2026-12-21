// SPDX-License-Identifier: CC0-1.0

//! `ListProxyVersions` over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! path a real SDK client takes: routing, deserialization, boundary constraint validation,
//! the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * the operation reports the versions this service offers for the proxy type the request
//!   names — one summary per version, each of the modelled `^\d+\.\d+$` form, in version
//!   order and never twice;
//! * every version it reports is one `CreateProxy` accepts and every later read reports, so
//!   the list is the set a caller may really choose from;
//! * `maxResults` is honoured inside the range the model publishes and refused outside it;
//! * a `nextToken` this service did not mint is refused rather than read as a start key.

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    ConfigurationFile, CreateProxyInput, CreateProxyOutput, GetProxyInput, GetProxyOutput,
    ListProxyVersionsInput, ListProxyVersionsOutput, ProxyConfiguration,
    ProxyIpAddressingConfiguration, ProxyIpConfiguration, ProxyNetworkUserConfiguration,
    ProxyVersionSummary, ProxyVpcUserConfiguration, SecurityGroupDetails, SubnetDetails,
    CREATE_PROXY_INPUT_SCHEMA, GET_PROXY_INPUT_SCHEMA, LIST_PROXY_VERSIONS_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::EmulatedService;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// This service's SigV4 signing name (`OPERATIONS.md`, "Wire protocol").
const SIGNING_NAME: &str = "elasticloadbalancing";

/// The Smithy service shape name, which is the `rpcv2Cbor` URI's service segment.
const SERVICE_SHAPE: &str = "ELBProxy";

/// The media type an `rpcv2Cbor` body is labelled with, in both directions.
const CBOR_CONTENT_TYPE: &str = "application/cbor";

/// The value the `smithy-protocol` header carries on that wire.
const CBOR_PROTOCOL: &str = "rpc-v2-cbor";

/// The only value `ProxyType` admits
/// (`smithy_query(query="shape",shape="ProxyType")`).
const PROXY_TYPE: &str = "envoy";

/// The IAM role every proxy below runs its configuration under, of the form `IamRoleArn`'s
/// pattern requires.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/elb-proxy";

/// What one dispatched request answered.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// The body as printable text, for an assertion message.
    fn render(&self) -> String {
        String::from_utf8_lossy(&self.body).escape_debug().to_string()
    }

    /// Whether the body carries `needle` as text. A CBOR text string is its UTF-8 bytes
    /// behind a length prefix, so this is how an error envelope's own code is read.
    fn mentions(&self, needle: &str) -> bool {
        self.body
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// The modelled output this answer carries, read back through the generated
    /// deserializer.
    fn output<O: DeserializableStruct>(&self, case: &str) -> O {
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&self.body);
        O::deserialize(&mut deserializer).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the response does not deserialize ({error}), body {}",
                self.render()
            )
        })
    }
}

/// One emulator over one shared engine, with Amazon EC2 mounted beside this service: the
/// subnets a proxy is placed in are EC2's facts, so a create needs it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// Dispatch one `rpcv2Cbor` request for `operation`, with `input` serialized against
    /// `schema`.
    async fn call<I: SerializableStruct>(
        &self,
        operation: &str,
        schema: &Schema,
        input: &I,
    ) -> Answer {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(schema, input)
            .expect("a serializable request body");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{SERVICE_SHAPE}/operation/{operation}"))
            .header("host", format!("elb-proxy.{REGION}.amazonaws.com"))
            .header("content-type", CBOR_CONTENT_TYPE)
            .header("smithy-protocol", CBOR_PROTOCOL)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDELBPROXYTEST/20260101/{REGION}/\
                     {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=0f0f"
                ),
            )
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.body().to_vec(),
        }
    }

    async fn list_versions(
        &self,
        proxy_type: &str,
        max_results: Option<i32>,
        next_token: Option<String>,
    ) -> Answer {
        self.call(
            "ListProxyVersions",
            LIST_PROXY_VERSIONS_INPUT_SCHEMA,
            &ListProxyVersionsInput {
                r#type: proxy_type.to_string(),
                max_results,
                next_token,
            },
        )
        .await
    }

    /// Every version the service offers for `proxy_type`, following `nextToken` to the end.
    async fn offered_versions(&self, case: &str, proxy_type: &str) -> Vec<ProxyVersionSummary> {
        let mut offered = Vec::new();
        let mut token = None;
        loop {
            let answered = self.list_versions(proxy_type, None, token.clone()).await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: ListProxyVersions expected 200, got {} with body {}",
                answered.status,
                answered.render()
            );
            let page = answered.output::<ListProxyVersionsOutput>(case);
            offered.extend(page.items);
            match page.next_token {
                Some(next) => token = Some(next),
                None => return offered,
            }
        }
    }

    /// The subnets the account has in [`REGION`], as the service that OWNS subnets reports
    /// them.
    fn account_subnets(&self) -> Vec<String> {
        let network = ec2::service_state(&*self.engine).expect("the EC2 store is mounted");
        let mut store = network.lock();
        store.ensure_default_network(REGION);
        store
            .subnets
            .values()
            .filter(|subnet| {
                subnet.availability_zone.as_deref().is_some_and(|zone| {
                    ::service_common::aws_availability_zones::region_of_zone(zone) == Some(REGION)
                })
            })
            .filter_map(|subnet| subnet.subnet_id.clone())
            .take(1)
            .collect()
    }
}

/// The smallest `CreateProxy` this service accepts, running `proxy_version`.
fn create_input(name: &str, proxy_version: &str, subnets: &[String]) -> CreateProxyInput {
    CreateProxyInput {
        name: name.to_string(),
        r#type: PROXY_TYPE.to_string(),
        proxy_version: proxy_version.to_string(),
        role_arn: ROLE_ARN.to_string(),
        configuration: ProxyConfiguration {
            configuration_file: Some(ConfigurationFile {
                configuration_bytes: b"listeners: []".to_vec(),
            }),
            configuration_archive: None,
        },
        network_configuration: ProxyNetworkUserConfiguration {
            ip_configuration: ProxyIpConfiguration {
                ip_addressing_configuration: ProxyIpAddressingConfiguration {
                    ipv4_addressability: "internal".to_string(),
                    ipv6_addressability: "off".to_string(),
                },
            },
            vpc_configuration: ProxyVpcUserConfiguration {
                subnets: subnets
                    .iter()
                    .map(|subnet_id| SubnetDetails {
                        subnet_id: subnet_id.clone(),
                    })
                    .collect(),
                security_groups: vec![SecurityGroupDetails {
                    security_group_id: "sg-0123456789abcdef0".to_string(),
                }],
            },
        },
        ..Default::default()
    }
}

/// `version` as the numbers it names, for an order assertion: the modelled form is
/// `^\d+\.\d+$`, whose text does not sort the way its number does.
fn version_numbers(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|component| component.parse::<u64>().unwrap_or(u64::MAX))
        .collect()
}

/// RULE: the operation reports the versions this service offers for the type the request
/// names — each of the modelled form, each for that type, in version order, each once.
#[tokio::test]
async fn offered_versions_are_reported_in_version_order() {
    let emulator = Emulator::new();
    let case = "the offered versions of the only proxy type";
    let offered = emulator.offered_versions(case, PROXY_TYPE).await;

    assert!(
        !offered.is_empty(),
        "case {case:?}: expected at least one version a caller can create a proxy with, got \
         none"
    );

    let mut seen = BTreeSet::new();
    let mut previous: Option<Vec<u64>> = None;
    for summary in &offered {
        assert_eq!(
            summary.r#type, PROXY_TYPE,
            "case {case:?}: expected every summary to name the type asked for, got {summary:?}"
        );
        let components: Vec<&str> = summary.version.split('.').collect();
        assert!(
            components.len() == 2
                && components.iter().all(|component| {
                    !component.is_empty() && component.chars().all(|digit| digit.is_ascii_digit())
                }),
            "case {case:?}: expected the modelled ^\\d+\\.\\d+$ form, got {summary:?}"
        );
        assert!(
            seen.insert(summary.version.clone()),
            "case {case:?}: expected each version once, got {:?} twice",
            summary.version
        );
        let numbers = version_numbers(&summary.version);
        if let Some(earlier) = previous {
            assert!(
                earlier < numbers,
                "case {case:?}: expected version order, got {earlier:?} before {numbers:?}"
            );
        }
        previous = Some(numbers);
    }
}

/// RULE: every version the operation reports is one a caller may really create a proxy
/// with — `CreateProxy` accepts it and every later read reports it back.
#[tokio::test]
async fn every_offered_version_creates_a_proxy_that_reports_it() {
    let emulator = Emulator::new();
    let case = "a proxy created with each offered version";
    let subnets = emulator.account_subnets();
    assert!(
        !subnets.is_empty(),
        "case {case:?}: expected the account to have a subnet to place a proxy in, got none"
    );

    for (index, summary) in emulator
        .offered_versions(case, PROXY_TYPE)
        .await
        .iter()
        .enumerate()
    {
        let name = format!("offered{index}");
        let created = emulator
            .call(
                "CreateProxy",
                CREATE_PROXY_INPUT_SCHEMA,
                &create_input(&name, &summary.version, &subnets),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: CreateProxy with the offered version {:?} expected 200, got {} \
             with body {}",
            summary.version,
            created.status,
            created.render()
        );
        let created = created.output::<CreateProxyOutput>(case);
        assert_eq!(
            created.proxy_version.clone(),
            Some(summary.version.clone()),
            "case {case:?}: expected the created proxy to run the offered version {:?}, got \
             {:?}",
            summary.version,
            created.proxy_version
        );

        let read = emulator
            .call(
                "GetProxy",
                GET_PROXY_INPUT_SCHEMA,
                &GetProxyInput {
                    proxy_identifier: created.arn.clone().unwrap_or_default(),
                },
            )
            .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetProxy expected 200, got {} with body {}",
            read.status,
            read.render()
        );
        assert_eq!(
            read.output::<GetProxyOutput>(case).proxy_version,
            Some(summary.version.clone()),
            "case {case:?}: expected the stored proxy to report the offered version {:?}",
            summary.version
        );
    }
}

/// RULE: `maxResults` is honoured inside the range the model publishes for it
/// (`smithy_query(query="operation",operation="ListProxyVersions")` reports `range 50..100`)
/// and the request is refused outside it — tested on each published bound and one past it.
#[tokio::test]
async fn max_results_is_honoured_on_its_bounds_and_refused_past_them() {
    let emulator = Emulator::new();
    let offered = emulator
        .offered_versions("the whole catalogue", PROXY_TYPE)
        .await
        .len();

    for (max_results, expected) in [
        (Some(50), 200_u16),
        (Some(100), 200),
        (Some(49), 400),
        (Some(101), 400),
        (Some(0), 400),
        (None, 200),
    ] {
        let case = format!("maxResults {max_results:?}");
        let answered = emulator.list_versions(PROXY_TYPE, max_results, None).await;
        assert_eq!(
            answered.status,
            expected,
            "case {case:?}: expected HTTP {expected}, got {} with body {}",
            answered.status,
            answered.render()
        );
        if expected != 200 {
            continue;
        }
        let page = answered.output::<ListProxyVersionsOutput>(&case);
        let cap = max_results.unwrap_or(i32::MAX);
        assert!(
            i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= cap,
            "case {case:?}: expected at most {cap} versions in a page, got {}",
            page.items.len()
        );
        // Every offered version fits in one page of each accepted size, so that page is the
        // last one and carries no token to resume from.
        assert_eq!(
            (page.items.len(), page.next_token.clone()),
            (offered, None),
            "case {case:?}: expected all {offered} offered versions and no nextToken, got \
             {page:?}"
        );
    }
}

/// RULE: a `nextToken` this service did not mint names no page to resume, so it is refused
/// with `ValidationException` rather than read as a start key.
#[tokio::test]
async fn a_token_this_service_did_not_mint_is_refused() {
    let emulator = Emulator::new();

    for token in [
        "not-a-token-this-service-minted",
        "envoy",
        "0",
        "zzzz",
        "%%%%",
    ] {
        let case = format!("nextToken {token:?}");
        let answered = emulator
            .list_versions(PROXY_TYPE, None, Some(token.to_string()))
            .await;
        assert_eq!(
            answered.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            answered.status,
            answered.render()
        );
        assert!(
            answered.mentions("ValidationException"),
            "case {case:?}: expected a ValidationException, got body {}",
            answered.render()
        );
    }
}
