// SPDX-License-Identifier: CC0-1.0

//! An optional, process-local reader for the root of a running HTTP deployment.
//! The caller provides a bounded transport to an already running workload. This
//! module never pulls images, interprets commands or dials a caller-supplied host.

use super::{endpoint_response, RtResponse, SdkBody, StatusCode};
use crate::state::{ContainerServicePublicTarget, StoredContainerService};

/// Identification read from the addressed service's active deployment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Route {
    pub address: ContainerServicePublicTarget,
    pub version: i32,
    pub scale: i32,
    pub container: String,
    pub image: String,
    pub port: u16,
}

/// A local reader must match the complete address and deployment to its
/// own live workload. None means the workload is unavailable.
pub type Reader = dyn Fn(&Route) -> Option<(u16, Vec<u8>)> + Send + Sync;

pub(super) enum Endpoint {
    Absent,
    Unsupported,
    Unavailable,
    Ready(Route),
}

pub(super) fn resolve(
    target: &ContainerServicePublicTarget,
    service: &StoredContainerService,
    supported: bool,
) -> Endpoint {
    let Some(active) = service.current_deployment() else {
        return Endpoint::Absent;
    };
    let Some(endpoint) = &active.public_endpoint else {
        return Endpoint::Absent;
    };
    if !supported {
        return Endpoint::Unsupported;
    }
    if service.is_disabled
        || service.state != "RUNNING"
        || !active.activated
        || active.state != "ACTIVE"
    {
        return Endpoint::Unavailable;
    }
    let Some(name) = endpoint.container_name.as_ref() else {
        return Endpoint::Unavailable;
    };
    let Some(port) = endpoint
        .container_port
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0)
    else {
        return Endpoint::Unavailable;
    };
    let Some(container) = active.containers.get(name) else {
        return Endpoint::Unavailable;
    };
    let Some(image) = &container.image else {
        return Endpoint::Unavailable;
    };
    if container
        .ports
        .as_ref()
        .and_then(|ports| ports.get(&port.to_string()))
        .map(String::as_str)
        != Some("HTTP")
    {
        return Endpoint::Unsupported;
    }
    Endpoint::Ready(Route {
        address: target.clone(),
        version: active.version,
        scale: service.scale,
        container: name.clone(),
        image: image.clone(),
        port,
    })
}

pub(super) fn deliver(reader: &Reader, route: &Route) -> RtResponse {
    let Some((status, bytes)) = reader(route)
        .filter(|(status, bytes)| (matches!(status, 200 | 400..=599)) && bytes.len() <= 65536)
    else {
        return endpoint_response("GET", 502, "Container response unavailable.\n");
    };
    let length = bytes.len().to_string();
    let mut resp = RtResponse::new(
        StatusCode::try_from(status).expect("bounded status"),
        SdkBody::from(bytes),
    );
    resp.headers_mut()
        .insert("content-type", "application/octet-stream");
    resp.headers_mut().insert("content-length", length);
    resp
}
