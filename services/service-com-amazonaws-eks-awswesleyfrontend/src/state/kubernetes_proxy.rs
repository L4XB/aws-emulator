// SPDX-License-Identifier: CC0-1.0

//! The `proxy` subresource of a Service and of a Pod: a request a client makes THROUGH
//! the cluster's API server to a workload inside the cluster, and what that workload
//! answers.
//!
//! # The rule this module implements
//!
//! A client outside the cluster cannot dial a `ClusterIP` Service: the address is
//! "reachable only from within the cluster". What it can do instead is ask the API server
//! to carry the request for it — `GET /api/v1/namespaces/{namespace}/services/{name}/proxy/{path}`
//! ("connect GET requests to proxy of Service"), and the same for a pod — and the answer
//! is the one the workload itself gives: the status, the media type and the bytes the
//! server behind it answered with. That is how a client that holds nothing but a
//! kubeconfig fetches the page a Deployment serves, and it is what `kubectl get --raw` of
//! such a path answers.
//!
//! WHERE the request goes is the cluster's own routing, the same one a program inside a
//! pod reaches ([`super::kubernetes_container_http_client`]): a Service carries it to one
//! of the pods standing ready behind the port it was asked for
//! ([`super::kubernetes_endpoints`]), and a pod is reached at its own address. The target
//! segment names the port the way a Kubernetes client writes it — `name`, `name:port`, or
//! `scheme:name:port` — and a Service that publishes exactly one port needs none.
//!
//! # What is real here
//!
//! Nothing here opens a socket or invents a body: the answer is the one the SERVER a pod's
//! container started gives for that request ([`super::kubernetes_pod_servers`]), read out
//! of the register this emulator's workloads publish one in. An address nothing of the
//! cluster is listening at is answered the way the API server answers a proxy it could not
//! reach — `503`, naming what it could not reach — rather than with a body nothing served.
//! A read: carrying one request moves nothing of the cluster.

use ::service_common::served_http_addresses::{AddressAnswer, ServedAddresses};

use super::kubernetes_endpoints::service_routes;
use super::kubernetes_objects::{ApiRefusal, ClusterObjects};
use super::kubernetes_services::ClusterAddress;

/// The subresource a request carried to a workload is addressed under.
pub const PROXY_SUBRESOURCE: &str = "proxy";

/// WHICH kind of object a request is carried to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proxied {
    /// A Service, which carries the request to one of the pods behind the port it was
    /// asked for.
    Service,
    /// One pod, reached at its own address.
    Pod,
}

/// What one proxied request is answered with: the status the workload answered, the media
/// type of what it served, and the bytes of it.
#[derive(Debug, Clone)]
pub struct ProxiedAnswer {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// The target one `proxy` path names: the object's own name and the port the request asks
/// for, as a Kubernetes client writes the two — `name`, `name:port`, or
/// `scheme:name:port`.
///
/// The SCHEME is read and dropped: this emulator's workloads answer a request in the
/// clear, so a client that asked for the other scheme is carried to the same server
/// rather than refused.
#[derive(Debug, Clone)]
pub struct ProxyTarget {
    name: String,
    /// The port the request asks for, and `None` for a target that named none.
    port: Option<i64>,
}

impl ProxyTarget {
    /// The target `segment` names, or the `Status` a segment naming no object is refused
    /// with.
    pub fn read(segment: &str) -> Result<Self, ApiRefusal> {
        let pieces: Vec<&str> = segment.split(':').collect();
        let (name, port) = match pieces.as_slice() {
            [name] => ((*name).to_string(), None),
            [name, port] => ((*name).to_string(), Some(*port)),
            // `scheme:name:port`, whose scheme this emulator's workloads do not vary by.
            [_scheme, name, port] => ((*name).to_string(), Some(*port)),
            _ => return Err(ApiRefusal::bad_request(INVALID_TARGET_MESSAGE)),
        };
        if name.is_empty() {
            return Err(ApiRefusal::bad_request(INVALID_TARGET_MESSAGE));
        }
        let port = match port {
            None => None,
            Some(port) => Some(
                port.parse::<i64>()
                    .map_err(|_| ApiRefusal::bad_request(INVALID_TARGET_MESSAGE))?,
            ),
        };
        Ok(Self { name, port })
    }

    /// The object's own name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// The `Status` message a target this server cannot read is refused with, in the wording
/// apimachinery words a path segment it could not read in.
const INVALID_TARGET_MESSAGE: &str =
    "the name of the object to proxy to must be \"<name>\", \"<name>:<port>\" or \
     \"<scheme>:<name>:<port>\"";

/// Carry one request to the object `target` of `namespace` and answer what it gave.
///
/// `path` is the path under the subresource, which is the path the workload's own server
/// is asked for; a request that named none asks for that server's root.
pub fn proxied(
    objects: &ClusterObjects,
    addresses: Option<&ServedAddresses>,
    kind: Proxied,
    namespace: &str,
    target: &ProxyTarget,
    method: &str,
    path: &str,
) -> Result<ProxiedAnswer, ApiRefusal> {
    let (address, port) = match kind {
        Proxied::Service => service_backend(objects, namespace, target)?,
        Proxied::Pod => pod_address(objects, namespace, target)?,
    };
    let answered = addresses.and_then(|addresses| {
        addresses.serve(
            &address,
            i32::try_from(port).unwrap_or_default(),
            method,
            &asked_path(path),
        )
    });
    // Nothing of this emulator is listening there, or what is listening answers nothing
    // for that request: the API server could not reach the workload, which is what it
    // reports rather than a body nothing served.
    let AddressAnswer {
        status,
        content_type,
        body,
    } = answered.ok_or_else(|| unreachable_refusal(kind, target.name()))?;
    Ok(ProxiedAnswer {
        status,
        content_type,
        body,
    })
}

/// The path the workload's own server is asked for: the path under the subresource, from
/// the root of that server.
#[must_use]
fn asked_path(path: &str) -> String {
    if path.is_empty() {
        return "/".to_string();
    }
    if path.starts_with('/') {
        return path.to_string();
    }
    format!("/{path}")
}

/// The `(address, port)` on a POD that one of the Service `target`'s backends is reached
/// at: the pods standing ready behind the port the request asked for
/// ([`service_routes`]), the first of them.
///
/// Refused where the Service cannot carry the request: one this cluster does not hold, one
/// with no address of its own, a port it does not publish, and a port nothing stands ready
/// behind — each in the sentence the API server refuses a proxy it could not reach with.
fn service_backend(
    objects: &ClusterObjects,
    namespace: &str,
    target: &ProxyTarget,
) -> Result<(String, i64), ApiRefusal> {
    let held = objects.namespace(namespace)?;
    let service = held
        .services
        .get(target.name())
        .ok_or_else(|| ApiRefusal::not_found("services", target.name()))?;
    let ClusterAddress::Allocated(address) = service.address else {
        return Err(unreachable_refusal(Proxied::Service, target.name()));
    };
    // The port the request asked for, and the one port a Service publishing exactly one
    // needs no client to name.
    let port = match target.port {
        Some(port) => port,
        None => match service.ports.as_slice() {
            [only] => only.port,
            _ => return Err(ApiRefusal::bad_request(NO_PORT_MESSAGE)),
        },
    };
    let routes = service_routes(objects);
    routes
        .get(&(address.to_string(), port))
        .and_then(|behind| behind.first().cloned())
        .ok_or_else(|| no_endpoints_refusal(target.name()))
}

/// The `(address, port)` one POD is reached at: the address the cluster's networking
/// plugin gave it and the port the request asked for.
fn pod_address(
    objects: &ClusterObjects,
    namespace: &str,
    target: &ProxyTarget,
) -> Result<(String, i64), ApiRefusal> {
    let held = objects.namespace(namespace)?;
    let pod = held
        .pods
        .get(target.name())
        .ok_or_else(|| ApiRefusal::not_found("pods", target.name()))?;
    let address = pod
        .address
        .as_ref()
        .ok_or_else(|| unreachable_refusal(Proxied::Pod, target.name()))?;
    // A pod declares the ports its containers offer; a request that named none is carried
    // to the first of them, and a pod that declares none is asked for the default port of
    // the scheme a request in the clear is made over.
    let port = target.port.unwrap_or_else(|| first_container_port(pod));
    Ok((address.address.clone(), port))
}

/// The default port a request in the clear is made to, which is what a pod declaring no
/// container port of its own is asked for.
const DEFAULT_PORT: i64 = 80;

/// The first port the containers of `pod` declare, and [`DEFAULT_PORT`] for a pod that
/// declares none.
#[must_use]
fn first_container_port(pod: &super::kubernetes_objects::PodObject) -> i64 {
    pod.spec
        .get("containers")
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|container| container.get("ports").and_then(::serde_json::Value::as_array))
        .flatten()
        .filter_map(|port| port.get("containerPort").and_then(::serde_json::Value::as_i64))
        .next()
        .unwrap_or(DEFAULT_PORT)
}

/// The `Status` the API server refuses a proxied request whose target names no port with:
/// a Service publishing several ports is asked for one of them by name.
const NO_PORT_MESSAGE: &str =
    "the port to proxy to must be named in the target when the service publishes more \
     than one";

/// The `Status` the API server answers a proxy it could not REACH with: the workload is
/// there and nothing of it is listening, which is a `503` naming what could not be
/// reached.
#[must_use]
fn unreachable_refusal(kind: Proxied, name: &str) -> ApiRefusal {
    let what = match kind {
        Proxied::Service => "service",
        Proxied::Pod => "pod",
    };
    ApiRefusal {
        status: 503,
        reason: "ServiceUnavailable",
        message: format!("error trying to reach {what} \"{name}\": connection refused"),
        resource: None,
    }
}

/// The `Status` the API server answers a Service proxy with no backend standing ready
/// behind the port asked for, in the wording it words that in.
#[must_use]
fn no_endpoints_refusal(name: &str) -> ApiRefusal {
    ApiRefusal {
        status: 503,
        reason: "ServiceUnavailable",
        message: format!("no endpoints available for service \"{name}\""),
        resource: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the target table: the case, the segment a client wrote, and the
    /// `(name, port)` it names — `None` for a segment naming no object at all.
    type TargetRow<'row> = (&'row str, &'row str, Option<(&'row str, Option<i64>)>);

    /// RULE: the target segment names the object and the port the way a Kubernetes client
    /// writes it, and a segment naming no object at all is refused.
    #[test]
    fn the_target_segment_names_the_object_and_the_port() {
        let rows: &[TargetRow<'_>] = &[
            ("the name alone", "web", Some(("web", None))),
            ("the name and a port", "web:8080", Some(("web", Some(8080)))),
            (
                "a scheme, the name and a port",
                "http:web:8080",
                Some(("web", Some(8080))),
            ),
            ("a port that is no number", "web:http", None),
            ("no name at all", ":8080", None),
            ("a segment of four pieces", "a:b:c:d", None),
        ];
        for (case, segment, expected) in rows {
            let read = ProxyTarget::read(segment)
                .ok()
                .map(|target| (target.name().to_string(), target.port));
            let read = read.as_ref().map(|(name, port)| (name.as_str(), *port));
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the path the workload's server is asked for is the path under the
    /// subresource, from that server's root — and a request that named none asks for the
    /// root itself.
    #[test]
    fn the_path_asked_for_is_the_one_under_the_subresource() {
        let rows: &[(&str, &str, &str)] = &[
            ("no path at all", "", "/"),
            ("a path under the subresource", "index.html", "/index.html"),
            ("a path already written from the root", "/pages/a", "/pages/a"),
            ("a path carrying a query", "index.html?v=2", "/index.html?v=2"),
        ];
        for (case, path, expected) in rows {
            let asked = asked_path(path);
            assert_eq!(
                asked, *expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }
}
