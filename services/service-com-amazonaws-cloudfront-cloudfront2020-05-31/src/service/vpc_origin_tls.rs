// SPDX-License-Identifier: CC0-1.0

//! Opt-in HTTPS transport for an embedded VPC origin. The operator binds an existing
//! ALB data plane and its public ACM identity to the ARN before making a viewer request.
//! All bytes stay inside the engine. A failed binding or handshake ends this fetch.

use crate::ops::types::VpcOriginEndpointConfig;
use aws_smithy_runtime_api::{
    client::result::ConnectorError,
    http::{Request, Response},
};
use aws_smithy_types::body::SdkBody;
use engine::{InMemoryEngine, ServiceState};
use http_body_util::{BodyExt, Full, Limited};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, ServerName},
    ClientConfig, RootCertStore,
};
use service_common::dialable_data_planes::{DialablePlane, DialablePlanes};
use std::{
    any::Any,
    collections::VecDeque,
    sync::{Arc, Weak},
};

#[derive(Default)]
struct Registry {
    enabled: bool,
    origins: Vec<Arc<Binding>>,
    events: VecDeque<Event>,
}

struct Binding {
    arn: String,
    authority: String,
    port: i32,
    name: ServerName<'static>,
    roots: RootCertStore,
    leaf: CertificateDer<'static>,
    plane: Weak<dyn DialablePlane>,
}

/// Public fixture information verified by the embedding application.
pub struct Listener<'a> {
    pub arn: &'a str,
    pub authority: &'a str,
    pub port: u16,
    pub dns_name: &'a str,
    pub root_pem: &'a str,
    pub leaf_pem: &'a str,
}

/// One origin request. Only completed TLS handshakes have a negotiated protocol.
#[derive(Debug)]
pub struct Event {
    pub arn: String,
    pub port: i32,
    pub protocol: Option<&'static str>,
    pub matched_leaf: bool,
    pub status: Option<u16>,
    pub outcome: &'static str,
}

/// Activate strict routing for VPC origins of this engine. Unknown destinations
/// must fail once strict routing is enabled, even if a distribution names a live domain.
pub fn enable(engine: &InMemoryEngine) {
    engine.state::<Registry>().lock().enabled = true;
}

/// Whether this engine opted into VPC origin listener routing.
pub fn enabled<Eng: Send + Sync + 'static>(engine: &Eng) -> bool {
    (engine as &dyn Any)
        .downcast_ref::<InMemoryEngine>()
        .is_some_and(|e| e.state::<Registry>().lock().enabled)
}

/// Register a host-supplied ALB identity. This function performs no DNS or network IO.
pub fn register(engine: &InMemoryEngine, target: Listener<'_>) -> Result<(), &'static str> {
    let addr: http::uri::Authority = target.authority.parse().map_err(|_| "authority")?;
    let dialed = DialablePlanes::of(engine)
        .and_then(|p| p.dialable(addr.host(), addr.port_u16()?))
        .ok_or("unregistered")?;
    if dialed.served_by != "elasticloadbalancing"
        || target.port == 0
        || !target.arn.contains(":loadbalancer/app/")
    {
        return Err("not an application load balancer");
    }
    let mut roots = RootCertStore::empty();
    let root =
        CertificateDer::from_pem_slice(target.root_pem.as_bytes()).map_err(|_| "invalid CA")?;
    roots.add(root).map_err(|_| "invalid trust anchor")?;
    let leaf =
        CertificateDer::from_pem_slice(target.leaf_pem.as_bytes()).map_err(|_| "invalid leaf")?;
    let name =
        ServerName::try_from(target.dns_name.to_owned()).map_err(|_| "invalid server name")?;
    let store = engine.state::<Registry>();
    let mut registry = store.lock();
    registry
        .origins
        .retain(|b| b.arn != target.arn && b.plane.strong_count() > 0);
    if registry.origins.len() >= 256 {
        return Err("registration limit");
    }
    registry.origins.push(Arc::new(Binding {
        arn: target.arn.to_owned(),
        authority: target.authority.to_owned(),
        port: i32::from(target.port),
        name,
        roots,
        leaf,
        plane: Arc::downgrade(&dialed.plane),
    }));
    registry.enabled = true;
    Ok(())
}

/// Drain the bounded event history of this engine without exposing certificate data.
pub fn drain(engine: &InMemoryEngine) -> Vec<Event> {
    engine.state::<Registry>().lock().events.drain(..).collect()
}

pub(super) struct Target {
    store: ServiceState<Registry>,
    binding: Option<Arc<Binding>>,
    endpoint: VpcOriginEndpointConfig,
}

pub(super) fn selected<Eng: Send + Sync + 'static>(
    engine: &Eng,
    config: Option<&VpcOriginEndpointConfig>,
) -> Option<Target> {
    let endpoint = config?;
    let engine = (engine as &dyn Any).downcast_ref::<InMemoryEngine>()?;
    let store = engine.state::<Registry>();
    let binding = {
        let registry = store.lock();
        if !registry.enabled {
            return None;
        }
        registry
            .origins
            .iter()
            .find(|b| b.arn == endpoint.arn)
            .cloned()
    };
    Some(Target {
        store,
        binding,
        endpoint: endpoint.clone(),
    })
}

impl Target {
    pub(super) async fn fetch(
        self,
        request: Request<SdkBody>,
    ) -> Result<Response<SdkBody>, ConnectorError> {
        let mut event = Event {
            arn: self.endpoint.arn.clone(),
            port: self.endpoint.https_port,
            protocol: None,
            matched_leaf: false,
            status: None,
            outcome: "pending",
        };
        let result = self.send(request, &mut event).await;
        event.outcome = match &result {
            Ok(_) => "received",
            Err(reason) => reason,
        };
        let mut registry = self.store.lock();
        if registry.events.len() >= 512 {
            registry.events.pop_front();
        }
        registry.events.push_back(event);
        result.map_err(|reason| ConnectorError::other(std::io::Error::other(reason).into(), None))
    }

    async fn send(
        &self,
        request: Request<SdkBody>,
        event: &mut Event,
    ) -> Result<Response<SdkBody>, &'static str> {
        let binding = self.binding.as_ref().ok_or("unknown-arn")?;
        let mut req = request.try_into_http1x().map_err(|_| "request")?;
        if req.uri().scheme_str() != Some("https") {
            return Err("scheme");
        }
        if req.uri().authority().map(|a| a.as_str()) != Some(binding.authority.as_str()) {
            return Err("authority");
        }
        if self.endpoint.https_port != binding.port {
            return Err("port");
        }
        let protocols = &self
            .endpoint
            .origin_ssl_protocols
            .as_ref()
            .ok_or("versions")?
            .items;
        let mut versions = Vec::new();
        if protocols.iter().any(|p| p == "TLSv1.3") {
            versions.push(&rustls::version::TLS13);
        }
        if protocols.iter().any(|p| p == "TLSv1.2") {
            versions.push(&rustls::version::TLS12);
        }
        if versions.is_empty() {
            return Err("versions");
        }
        let provider = service_common::acm_certificate_termination::provider();
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&versions)
            .map_err(|_| "versions")?
            .with_root_certificates(binding.roots.clone())
            .with_no_client_auth();
        let plane = binding.plane.upgrade().ok_or("closed")?;
        let pipe = plane.dial(None).await.map_err(|_| "dial")?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(binding.name.clone(), pipe)
            .await
            .map_err(|_| "handshake")?;
        let session = tls.get_ref().1;
        event.protocol = Some(match session.protocol_version() {
            Some(rustls::ProtocolVersion::TLSv1_2) => "TLSv1.2",
            Some(rustls::ProtocolVersion::TLSv1_3) => "TLSv1.3",
            _ => return Err("protocol"),
        });
        event.matched_leaf =
            session.peer_certificates().and_then(|chain| chain.first()) == Some(&binding.leaf);
        if !event.matched_leaf {
            return Err("leaf");
        }
        let path = req.uri().path_and_query().ok_or("path")?.clone();
        *req.uri_mut() = http::Uri::builder()
            .path_and_query(path)
            .build()
            .map_err(|_| "path")?;
        let (parts, body) = req.into_parts();
        let payload = bytes::Bytes::copy_from_slice(body.bytes().ok_or("body")?);
        let message = http::Request::from_parts(parts, Full::new(payload));
        let (mut client, connection) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
                .await
                .map_err(|_| "http")?;
        let transfer = async {
            let response = client.send_request(message).await.map_err(|_| "response")?;
            let (parts, body) = response.into_parts();
            let data = Limited::new(body, 16 * 1024 * 1024)
                .collect()
                .await
                .map_err(|_| "response-body")?
                .to_bytes();
            event.status = Some(parts.status.as_u16());
            Response::try_from(http::Response::from_parts(parts, SdkBody::from(data)))
                .map_err(|_| "response-format")
        };
        tokio::pin!(transfer);
        tokio::select! {
            answer=&mut transfer=>answer,
            _=connection=>transfer.await,
        }
    }
}
