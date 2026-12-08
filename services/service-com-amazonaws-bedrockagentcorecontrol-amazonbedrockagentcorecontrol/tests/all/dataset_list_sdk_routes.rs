// SPDX-License-Identifier: CC0-1.0

//! The dataset listing addressed by the request line a GENERATED CLIENT of this service
//! builds for it, rather than by a URI written here.
//!
//! RULE: whichever of a listing's request lines a client is generated for, the listing is
//! served — the collection read `GET /datasets` and the modelled `POST /datasets/list` are
//! two addresses of one operation (`src/service/dataset_collection_reads.rs`). The wire
//! suite `dataset_collection_reads.rs` drives both lines by hand; this one drives whichever
//! line a real AWS SDK client of this service builds, through the emulator's own in-process
//! front door and its own credentials, and REPORTS that line when the call is not served —
//! a client whose line this service does not answer is exactly the defect this covers.

use std::sync::{Arc, Mutex};

use aws_smithy_runtime_api::box_error::BoxError;
use aws_smithy_runtime_api::client::interceptors::context::BeforeTransmitInterceptorContextRef;
use aws_smithy_runtime_api::client::interceptors::Intercept;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::config_bag::ConfigBag;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The region the client signs for.
const REGION: &str = "us-west-2";

/// Records the method and URI of every request the client transmits, so a failure names the
/// request line the service did not answer.
#[derive(Debug, Clone, Default)]
struct RequestLines(Arc<Mutex<Vec<String>>>);

impl RequestLines {
    fn recorded(&self) -> Vec<String> {
        self.0.lock().expect("the recorder is not poisoned").clone()
    }
}

impl Intercept for RequestLines {
    fn name(&self) -> &'static str {
        "RequestLines"
    }

    fn read_before_transmit(
        &self,
        context: &BeforeTransmitInterceptorContextRef<'_>,
        _components: &RuntimeComponents,
        _cfg: &mut ConfigBag,
    ) -> Result<(), BoxError> {
        let request = context.request();
        self.0
            .lock()
            .expect("the recorder is not poisoned")
            .push(format!("{} {}", request.method(), request.uri()));
        Ok(())
    }
}

#[tokio::test]
async fn the_listing_is_served_at_the_request_line_a_generated_client_builds() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));

    let lines = RequestLines::default();
    let config = aws_sdk_bedrockagentcorecontrol::Config::builder()
        .behavior_version(aws_sdk_bedrockagentcorecontrol::config::BehaviorVersion::latest())
        .region(aws_sdk_bedrockagentcorecontrol::config::Region::new(
            REGION.to_string(),
        ))
        .endpoint_url(format!(
            "https://bedrock-agentcore-control.{REGION}.amazonaws.com"
        ))
        .http_client(EmbeddedEmulator::from_router(router.clone()).http_client())
        .credentials_provider(
            EmbeddedEmulator::from_router(router.clone()).aws_credentials_provider(),
        )
        .interceptor(lines.clone())
        .retry_config(aws_sdk_bedrockagentcorecontrol::config::retry::RetryConfig::disabled())
        .timeout_config(
            aws_sdk_bedrockagentcorecontrol::config::timeout::TimeoutConfig::disabled(),
        )
        .identity_cache(aws_sdk_bedrockagentcorecontrol::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            aws_sdk_bedrockagentcorecontrol::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    let client = aws_sdk_bedrockagentcorecontrol::Client::from_conf(config);

    // A fresh account holds no dataset, so the page is the empty one — what is under test
    // is that the client's own request line is ANSWERED, not what the page holds, which the
    // wire suite covers over a stocked store.
    let listed = client.list_datasets().send().await;
    let addressed = lines.recorded();
    assert!(
        listed.is_ok(),
        "the listing must be served at the line this client addressed it by \
         ({addressed:?}), got {listed:?}"
    );
    assert_eq!(
        listed.expect("the listing is served").datasets().len(),
        0,
        "case empty-account: a fresh account holds no dataset, addressed by {addressed:?}"
    );
    assert_eq!(
        addressed.len(),
        1,
        "the client makes one request per call, got {addressed:?}"
    );
}
