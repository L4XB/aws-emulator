// SPDX-License-Identifier: CC0-1.0

//! A command a client RUNS inside a container of a running pod, over the address the
//! cluster itself publishes.
//!
//! The RULE under test: **a command a client asks for through a pod's `exec`
//! subresource is served by SWITCHING the connection to a remote-command protocol — the
//! `101` RFC 9110 §15.2.2 gives a protocol change, naming the protocol both sides agreed
//! on — and carrying the command's own descriptors on it, each message prefixed by the
//! channel it belongs to (`1` standard output, `2` standard error, `3` the command's
//! outcome). The command runs INSIDE the addressed container of a running pod, so what
//! it writes, what it reads and what it reaches are that container's own: its
//! environment, its standard input, the exit status its program ended with and the
//! cluster Services its pod can reach. A request that asked for no such switch, and one
//! addressing a pod or a container that cannot run a command, is refused with the
//! `Status` the API server refuses it with rather than switched.**
//!
//! The rows differ along what the rule generalises over: which descriptors the command
//! writes on, the status it exits with, whether it reads standard input, whether a
//! terminal is attached (one stream rather than two), whether the container has the
//! program at all, and what the command reaches — the container's own environment and a
//! ClusterIP Service fetched by its cluster DNS name from inside the pod.
//!
//! The client is a REAL one: the TLS the cluster's published certificate authority is
//! the only trust anchor for ([`crate::kubernetes_api::tls_connection`]), the opening
//! handshake and the frames of the maintained WebSocket implementation on top of it, and
//! the channel protocol read back byte by byte. The node the pods run on is a real
//! Amazon EC2 instance created through EC2's own API, because a pod's address is a
//! secondary private address of its node's interface and a Service reaches a pod by that
//! address. Every wait is for a CONDITION, re-read until it holds or a generous deadline
//! passes; nothing here measures elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{
    account_bearer_token, dial, dial_as, kubeconfig_of, poll_until_active, tls_connection,
    ApiAnswer, Kubeconfig,
};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::wire::{call, encode_label, Answer};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod-start and container-run spans, and nothing
/// here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long one exec conversation is given to come back, which is only a backstop: the
/// command is performed in process, so a case that reaches this has not answered at all.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);

/// The namespace every object of this suite lives in — the one Kubernetes creates with
/// the cluster.
const NAMESPACE: &str = "default";

/// The image every pod of this suite runs: a reference no registry this emulator holds
/// answers for, so nothing is decided about the pull and what is under test is the
/// container's own program.
const IMAGE: &str = "registry.example.com/probe:1";

/// The container every pod of this suite declares.
const CONTAINER: &str = "app";

/// The pod a command is run inside, and the pod serving the page it fetches.
const CLIENT_POD: &str = "exec-client";
const BACKEND_POD: &str = "exec-backend";

/// The Service in front of that backend, and the port it is reached on.
const SERVICE: &str = "exec-web";
const SERVICE_PORT: u16 = 8080;

/// The page the backend serves, which is what a fetch from inside the client pod must
/// answer with.
const PAGE: &str = "the page behind the service\n";

/// A value declared on the client pod's container the way `Container.env` declares one,
/// so a command that reports it reports the container's OWN environment.
const SENTINEL: (&str, &str) = ("SENTINEL", "read-from-the-container");

/// The remote-command protocol a current client offers, which is the newest this server
/// speaks.
pub(crate) const PROTOCOL: &str = "v5.channel.k8s.io";

/// The channels the command's descriptors travel on, as the protocol numbers them.
const STANDARD_INPUT_CHANNEL: u8 = 0;
const STANDARD_OUTPUT_CHANNEL: u8 = 1;
const STANDARD_ERROR_CHANNEL: u8 = 2;
const OUTCOME_CHANNEL: u8 = 3;
const CLOSE_CHANNEL: u8 = 255;

/// The emulator under test: Amazon EKS and Amazon EC2 over ONE shared engine. EC2 owns
/// the VPC, the subnet and the instance the cluster's node is, and a pod's address is a
/// secondary private address of that instance's own interface.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// The Amazon EC2 API version an `ec2Query` body carries.
const EC2_API_VERSION: &str = "2016-11-15";

/// One `ec2Query` call to Amazon EC2, answering the XML body it wrote: an
/// `application/x-www-form-urlencoded` POST carrying `Action=<Operation>`.
///
/// Every network resource this suite's node is made of is created through EC2's OWN API,
/// never written into a store by hand.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}\
                 /ec2/aws4_request, SignedHeaders=host;x-amz-date, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: expected EC2 {action} to answer 200, got {status} with {payload}"
    );
    payload
}

/// The text of the FIRST `<name>` element of an `ec2Query` answer — the minted id a
/// create reports.
fn ec2_element(xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml
        .find(&open)
        .unwrap_or_else(|| panic!("setup: no <{name}> in {xml}"))
        + open.len();
    let end = xml[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("setup: no </{name}> in {xml}"))
        + start;
    xml[start..end].to_string()
}

/// A cluster whose one node is a real Amazon EC2 instance, so the pods it runs are
/// ADDRESSED out of the subnet that instance sits in.
///
/// The router and the engine come back with the kubeconfig so the caller HOLDS them: the
/// published address is served by this emulator's own listener, which lives as long as
/// they do.
///
/// `pub(crate)` so the suite over the subresources a client reads a workload's own answer
/// through ([`crate::kubernetes_object_subresources`]) reaches an ADDRESSED pod the same
/// way: a pod with no address of its own has nothing listening at one.
pub(crate) async fn cluster_with_an_addressed_node(
    cluster: &str,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Kubeconfig) {
    let (router, engine) = emulator();
    // The network the cluster's nodes and pods live in, built through EC2's own API.
    let vpc = ec2_element(&ec2(&router, "CreateVpc", &[("CidrBlock", "10.0.0.0/16")]).await, "vpcId");
    let mut subnets = Vec::new();
    for (block, zone) in [("10.0.1.0/24", "a"), ("10.0.2.0/24", "b")] {
        subnets.push(ec2_element(
            &ec2(
                &router,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", block),
                    ("AvailabilityZone", &format!("{REGION}{zone}")),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    let created = call(
        &router,
        REGION,
        "POST",
        "/clusters",
        &json!({
            "name": cluster,
            "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
            "resourcesVpcConfig": { "subnetIds": subnets },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: the cluster {cluster:?} must be created, got {created:?}"
    );
    let described = poll_until_active(&router, REGION, cluster).await;
    let config = kubeconfig_of(cluster, &described);

    // The node group whose capacity the pods are placed on, and the instance it
    // launched: the instance is a real Amazon EC2 one, whose primary interface is where
    // a pod's address is taken.
    let nodegroup = "runners";
    let created = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{}/node-groups", encode_label(cluster)),
        &json!({
            "nodegroupName": nodegroup,
            "subnets": subnets,
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: the node group must be created, got {created:?}"
    );
    nodegroup_until_active(&router, cluster, nodegroup).await;
    let launched = ec2(
        &router,
        "RunInstances",
        &[
            ("ImageId", "ami-0abcdef1234567890"),
            ("InstanceType", "t3.medium"),
            ("SubnetId", &subnets[0]),
            ("MinCount", "1"),
            ("MaxCount", "1"),
        ],
    )
    .await;
    let instance_id = ec2_element(&launched, "instanceId");
    let private_address = ec2_element(&launched, "privateIpAddress");
    register_nodes(
        &engine,
        cluster,
        nodegroup,
        std::slice::from_ref(&instance(
            &instance_id,
            &format!("{REGION}a"),
            "t3.medium",
            &private_address,
        )),
    );
    (router, engine, config)
}

/// `DescribeNodegroup` until the node group reports `ACTIVE`, which is when its nodes
/// have joined the cluster.
async fn nodegroup_until_active(router: &MultiServiceRouter, cluster: &str, nodegroup: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described: Answer = call(
            router,
            REGION,
            "GET",
            &format!(
                "/clusters/{}/node-groups/{}",
                encode_label(cluster),
                encode_label(nodegroup)
            ),
            "",
        )
        .await;
        if described.body["nodegroup"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the node group never reported ACTIVE; the last answer was {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create the pod `pod` with `spec` through the published address, carrying `labels` —
/// which is what a Service's selector names a pod by.
async fn create_pod(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    labels: Value,
    spec: Value,
) {
    let created = dial(
        config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        Some(&json!({
            "metadata": { "name": pod, "labels": labels },
            "spec": spec,
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the pod {pod:?} must be created, got {created:?}"
    );
}

/// Poll the pod `pod` until `holds` answers true, and answer the last read.
async fn pod_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The cluster of this suite with its two pods and the Service in front of the backend,
/// once every one of them is ready: the backend serving the page, the client pod running,
/// and the Service's endpoints carrying the backend's address.
async fn cluster_with_two_pods(
    cluster: &str,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Kubeconfig) {
    let (router, engine, config) = cluster_with_an_addressed_node(cluster).await;
    let case = "the suite's own cluster";

    // The backend: a container whose program writes the page and then replaces itself
    // with a server, which is what keeps the pod running.
    create_pod(
        &config,
        case,
        BACKEND_POD,
        // The label the Service's selector names, which is what puts this pod — and
        // only this pod — behind it.
        json!({ "app": SERVICE }),
        json!({
            "restartPolicy": "Always",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": [
                    "sh",
                    "-c",
                    format!(
                        "mkdir -p /www && printf '%s' \"$PAGE\" > /www/index.html && \
                         exec httpd -f -p {SERVICE_PORT} -h /www"
                    ),
                ],
                "env": [{ "name": "PAGE", "value": PAGE }],
            }],
        }),
    )
    .await;
    // The client: a container running a server of its own, so the pod stays Running and
    // a command can be run inside it.
    create_pod(
        &config,
        case,
        CLIENT_POD,
        json!({ "app": "exec-client" }),
        json!({
            "restartPolicy": "Always",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["httpd", "-f", "-p", "9090", "-h", "/www"],
                "env": [{ "name": SENTINEL.0, "value": SENTINEL.1 }],
            }],
        }),
    )
    .await;
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/services"),
        Some(&json!({
            "metadata": { "name": SERVICE },
            "spec": {
                "selector": { "app": SERVICE },
                "ports": [{ "port": SERVICE_PORT, "targetPort": SERVICE_PORT }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the Service must be created, got {created:?}"
    );

    for pod in [BACKEND_POD, CLIENT_POD] {
        let running = pod_until(&config, case, pod, "the pod to run", |read| {
            read.body["status"]["phase"] == json!("Running")
        })
        .await;
        assert!(
            running.body["status"]["podIP"].is_string(),
            "case {case:?}: the pod {pod:?} must hold an address of its node's subnet, \
             got {running:?}"
        );
    }
    (router, engine, config)
}

/// What one exec conversation came to: what the command wrote on each channel, and the
/// outcome object the error channel carried.
#[derive(Debug, Default)]
pub(crate) struct Carried {
    standard_output: Vec<u8>,
    standard_error: Vec<u8>,
    outcome: Value,
    /// The protocol the `101` named, which is what the two sides agreed on.
    protocol: String,
}

impl Carried {
    /// What the command wrote on standard output, as the text a client reads.
    pub(crate) fn output(&self) -> String {
        String::from_utf8_lossy(&self.standard_output).to_string()
    }

    /// The same for standard error.
    fn errors(&self) -> String {
        String::from_utf8_lossy(&self.standard_error).to_string()
    }
}

/// The exec path and query a client asks a command with: one `command` parameter per
/// word, and the descriptors it attaches.
pub(crate) fn exec_target(
    pod: &str,
    container: Option<&str>,
    command: &[&str],
    flags: &[(&str, &str)],
) -> String {
    let mut target = format!("/api/v1/namespaces/{NAMESPACE}/pods/{pod}/exec?");
    let mut parameters: Vec<String> = command
        .iter()
        .map(|word| format!("command={}", encode_label(word)))
        .collect();
    if let Some(container) = container {
        parameters.push(format!("container={}", encode_label(container)));
    }
    for (name, value) in flags {
        parameters.push(format!("{name}={value}"));
    }
    target.push_str(&parameters.join("&"));
    target
}

/// Run `command` inside the container of `pod` the way a client does: dial the published
/// address, ask for the connection to be switched to the remote-command protocol, and
/// read the command's channels off it until the server ends the conversation.
///
/// `Err` is the refusal the request was answered with instead of a switch: the status and
/// the `Status` object carried with it.
pub(crate) async fn exec(
    config: &Kubeconfig,
    case: &str,
    target: &str,
    protocols: &str,
    input: Option<&str>,
) -> Result<Carried, (u16, Value)> {
    let authority = config
        .endpoint
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint must be an https URL"))
        .to_string();
    let stream = tls_connection(&config.endpoint, &config.certificate_authority_pem)
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published endpoint must accept a TLS client: {error}")
        });
    // The opening handshake a client writes (RFC 6455 §4.1): the fields that ask for the
    // switch, the version it speaks, a fresh key of its own, and the remote-command
    // protocols it offers — beside the credential the API server authenticates it by.
    let request = http::Request::builder()
        .uri(format!("wss://{authority}{target}"))
        .header("Host", &authority)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header(
            "Sec-WebSocket-Key",
            tokio_tungstenite::tungstenite::handshake::client::generate_key(),
        )
        .header("Authorization", account_bearer_token())
        .header("Sec-WebSocket-Protocol", protocols)
        .body(())
        .unwrap_or_else(|error| panic!("case {case:?}: the request must be built: {error}"));
    let (mut socket, response) =
        match tokio_tungstenite::client_async(request, stream).await {
            Ok(opened) => opened,
            Err(SocketError::Http(refusal)) => {
                let status = refusal.status().as_u16();
                let body = refusal.body().clone().unwrap_or_default();
                let document: Value =
                    serde_json::from_slice(&body).unwrap_or(Value::Null);
                return Err((status, document));
            }
            Err(error) => panic!("case {case:?}: the handshake must be answered: {error}"),
        };
    assert_eq!(
        response.status().as_u16(),
        101,
        "case {case:?}: an exec is answered by switching the connection, got {response:?}"
    );
    let protocol = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();

    if let Some(input) = input {
        let mut message = vec![STANDARD_INPUT_CHANNEL];
        message.extend_from_slice(input.as_bytes());
        socket
            .send(Message::Binary(bytes::Bytes::from(message)))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the command's input must be written: {error}")
            });
        // The client states that it will write no more of that channel, which is how a
        // command reading its input reaches the end of it.
        socket
            .send(Message::Binary(bytes::Bytes::from(vec![
                CLOSE_CHANNEL,
                STANDARD_INPUT_CHANNEL,
            ])))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the input's close must be written: {error}")
            });
    }

    let mut carried = Carried {
        protocol,
        ..Carried::default()
    };
    let read = tokio::time::timeout(EXCHANGE_DEADLINE, async {
        while let Some(message) = socket.next().await {
            match message {
                Ok(Message::Binary(bytes)) => {
                    let Some((channel, payload)) = bytes.split_first() else {
                        continue;
                    };
                    match *channel {
                        STANDARD_OUTPUT_CHANNEL => {
                            carried.standard_output.extend_from_slice(payload);
                        }
                        STANDARD_ERROR_CHANNEL => {
                            carried.standard_error.extend_from_slice(payload);
                        }
                        OUTCOME_CHANNEL => {
                            carried.outcome = serde_json::from_slice(payload)
                                .unwrap_or(Value::Null);
                        }
                        other => panic!(
                            "case {case:?}: the server wrote on channel {other}, which carries \
                             nothing of a command"
                        ),
                    }
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(error) => panic!("case {case:?}: the connection must carry frames: {error}"),
            }
        }
    })
    .await;
    assert!(
        read.is_ok(),
        "case {case:?}: the command's conversation must be answered and ended by the server"
    );
    Ok(carried)
}

/// One row of the command table.
struct Row {
    case: &'static str,
    /// The argument vector the client asks for.
    command: Vec<String>,
    /// The standard input it attaches, if any.
    input: Option<&'static str>,
    /// Whether it attaches a terminal, which is one stream for both output descriptors.
    tty: bool,
    /// What the command must have written on each descriptor.
    output: String,
    errors: String,
    /// The outcome the error channel must carry: the status and, for a command that
    /// exited non-zero, the code its cause names.
    status: &'static str,
    exit_code: Option<i32>,
}

#[tokio::test]
async fn a_command_run_inside_a_container_is_carried_on_the_switched_connection() {
    let (_router, _engine, config) = cluster_with_two_pods("exec-cluster").await;
    let fetched = format!(
        "http://{SERVICE}.{NAMESPACE}.svc.cluster.local:{SERVICE_PORT}/index.html"
    );

    // The rows: what the command writes, the status it exits with, what it reads, what
    // it reaches, and whether a terminal is attached.
    let rows = vec![
        Row {
            case: "a command that writes to standard output",
            command: vec!["sh".into(), "-c".into(), "echo hello".into()],
            input: None,
            tty: false,
            output: "hello\n".to_string(),
            errors: String::new(),
            status: "Success",
            exit_code: None,
        },
        Row {
            case: "a command that writes to both descriptors and exits non-zero",
            command: vec![
                "sh".into(),
                "-c".into(),
                "echo out; echo err 1>&2; exit 7".into(),
            ],
            input: None,
            tty: false,
            output: "out\n".to_string(),
            errors: "err\n".to_string(),
            status: "Failure",
            exit_code: Some(7),
        },
        Row {
            case: "a command reading the container's own environment",
            command: vec![
                "sh".into(),
                "-c".into(),
                format!("printf '%s' \"${}\"", SENTINEL.0),
            ],
            input: None,
            tty: false,
            // `printf '%s'` writes no line terminator, so the bytes are the value alone.
            output: SENTINEL.1.to_string(),
            errors: String::new(),
            status: "Success",
            exit_code: None,
        },
        Row {
            case: "a command reading the standard input the client attached",
            command: vec!["cat".into()],
            input: Some("piped through the connection\n"),
            tty: false,
            output: "piped through the connection\n".to_string(),
            errors: String::new(),
            status: "Success",
            exit_code: None,
        },
        Row {
            case: "a command with a terminal attached, whose two descriptors are one stream",
            command: vec!["sh".into(), "-c".into(), "echo out; echo err 1>&2".into()],
            input: None,
            tty: true,
            output: "out\nerr\n".to_string(),
            errors: String::new(),
            status: "Success",
            exit_code: None,
        },
        Row {
            case: "a command fetching a cluster Service by its DNS name from inside the pod",
            command: vec![
                "wget".into(),
                "-q".into(),
                "-T".into(),
                "5".into(),
                "-O-".into(),
                fetched.clone(),
            ],
            input: None,
            tty: false,
            output: PAGE.to_string(),
            errors: String::new(),
            status: "Success",
            exit_code: None,
        },
        Row {
            case: "a command the container has no program for",
            command: vec!["definitely-not-installed".into()],
            input: None,
            tty: false,
            output: String::new(),
            errors: String::new(),
            status: "Failure",
            exit_code: None,
        },
    ];

    for row in &rows {
        let Row {
            case,
            command,
            input,
            tty,
            output,
            errors,
            status,
            exit_code,
        } = row;
        let words: Vec<&str> = command.iter().map(String::as_str).collect();
        let mut flags: Vec<(&str, &str)> = vec![("stdout", "true")];
        if *tty {
            flags.push(("tty", "true"));
        } else {
            flags.push(("stderr", "true"));
        }
        if input.is_some() {
            flags.push(("stdin", "true"));
        }
        let target = exec_target(CLIENT_POD, Some(CONTAINER), &words, &flags);
        let carried = exec(&config, case, &target, PROTOCOL, *input)
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: the command must be run, got the refusal {refusal:?}")
            });
        assert_eq!(
            carried.protocol, PROTOCOL,
            "case {case:?}: the switch names the protocol both sides agreed on, got {:?}",
            carried.protocol
        );
        assert_eq!(
            carried.output(),
            *output,
            "case {case:?}: expected {output:?} on standard output, got {:?}",
            carried.output()
        );
        assert_eq!(
            carried.errors(),
            *errors,
            "case {case:?}: expected {errors:?} on standard error, got {:?}",
            carried.errors()
        );
        assert_eq!(
            carried.outcome["status"],
            json!(status),
            "case {case:?}: expected the {status} outcome, got {:?}",
            carried.outcome
        );
        match exit_code {
            Some(code) => {
                assert_eq!(
                    carried.outcome["details"]["causes"][0],
                    json!({ "reason": "ExitCode", "message": code.to_string() }),
                    "case {case:?}: the outcome's cause carries the exit code, got {:?}",
                    carried.outcome
                );
                assert_eq!(
                    carried.outcome["message"],
                    json!(format!("command terminated with exit code {code}")),
                    "case {case:?}: expected the sentence a client prints, got {:?}",
                    carried.outcome
                );
            }
            None if *status == "Failure" => {
                // Nothing ran, so no exit status is claimed: what the client reads is
                // the runtime's account of a command it could not start, naming the
                // program.
                let message = carried.outcome["message"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    message.contains(command[0].as_str()) && message.contains("not found"),
                    "case {case:?}: expected the account of a command that was not \
                     started, got {:?}",
                    carried.outcome
                );
                assert_eq!(
                    carried.outcome["details"],
                    Value::Null,
                    "case {case:?}: a command nothing ran claims no exit code, got {:?}",
                    carried.outcome
                );
            }
            None => {}
        }
    }
}

/// One row of the refusal table.
struct RefusalRow {
    case: &'static str,
    /// The exec target the client asks for.
    target: String,
    /// Whether the client asks for the connection to be switched at all, and to which
    /// protocols.
    protocols: Option<&'static str>,
    status: u16,
    /// The sentence the `Status` must carry.
    message: String,
    reason: &'static str,
}

#[tokio::test]
async fn the_exec_subresource_refuses_what_it_cannot_run() {
    let (_router, _engine, config) = cluster_with_two_pods("exec-refusal-cluster").await;

    // A pod whose container runs to its end, which is a pod with nothing left to run a
    // command in.
    let terminated = "exec-terminated";
    create_pod(
        &config,
        "a pod that terminated",
        terminated,
        json!({ "app": "exec-terminated" }),
        json!({
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["sh", "-c", "echo done"],
            }],
        }),
    )
    .await;
    pod_until(
        &config,
        "a pod that terminated",
        terminated,
        "the pod to terminate",
        |read| read.body["status"]["phase"] == json!("Succeeded"),
    )
    .await;

    let attached: &[(&str, &str)] = &[("stdout", "true"), ("stderr", "true")];
    let rows = vec![
        RefusalRow {
            case: "a request that asked for no switch at all",
            target: exec_target(CLIENT_POD, Some(CONTAINER), &["sh", "-c", "echo hi"], attached),
            protocols: None,
            status: 400,
            message: "Upgrade request required".to_string(),
            reason: "BadRequest",
        },
        RefusalRow {
            case: "a request offering only a protocol this server does not speak",
            target: exec_target(CLIENT_POD, Some(CONTAINER), &["sh", "-c", "echo hi"], attached),
            protocols: Some("base64.channel.k8s.io"),
            status: 400,
            message: "Upgrade request required".to_string(),
            reason: "BadRequest",
        },
        RefusalRow {
            case: "a container the pod declares none of",
            target: exec_target(CLIENT_POD, Some("sidecar"), &["sh", "-c", "echo hi"], attached),
            protocols: Some(PROTOCOL),
            status: 400,
            message: format!("container sidecar is not valid for pod {CLIENT_POD}"),
            reason: "BadRequest",
        },
        RefusalRow {
            case: "a pod this cluster does not hold",
            target: exec_target("no-such-pod", Some(CONTAINER), &["sh", "-c", "echo hi"], attached),
            protocols: Some(PROTOCOL),
            status: 404,
            message: "pods \"no-such-pod\" not found".to_string(),
            reason: "NotFound",
        },
        RefusalRow {
            case: "a pod whose containers have terminated",
            target: exec_target(terminated, Some(CONTAINER), &["sh", "-c", "echo hi"], attached),
            protocols: Some(PROTOCOL),
            status: 400,
            message: "cannot exec into a container in a completed pod; current phase is \
                      Succeeded"
                .to_string(),
            reason: "BadRequest",
        },
        RefusalRow {
            case: "a request naming no command",
            target: exec_target(CLIENT_POD, Some(CONTAINER), &[], attached),
            protocols: Some(PROTOCOL),
            status: 400,
            message: "a command must be specified to run in the container".to_string(),
            reason: "BadRequest",
        },
        RefusalRow {
            case: "a request attaching no descriptor",
            target: exec_target(CLIENT_POD, Some(CONTAINER), &["sh", "-c", "echo hi"], &[]),
            protocols: Some(PROTOCOL),
            status: 400,
            message: "you must specify at least 1 of stdin, stdout, stderr".to_string(),
            reason: "BadRequest",
        },
    ];

    for row in &rows {
        let RefusalRow {
            case,
            target,
            protocols,
            status,
            message,
            reason,
        } = row;
        let (answered, document) = match protocols {
            // A client that asks for no switch makes an ordinary request, and reads the
            // refusal as the `Status` object every other refusal of this API server is.
            None => {
                let refused = dial(&config, case, "POST", target, None).await;
                (refused.status, refused.body)
            }
            Some(protocols) => match exec(&config, case, target, protocols, None).await {
                Ok(carried) => panic!(
                    "case {case:?}: the request must be refused rather than switched, got \
                     {carried:?}"
                ),
                Err(refusal) => refusal,
            },
        };
        assert_eq!(
            answered, *status,
            "case {case:?}: expected the status the API server refuses it with, got \
             {answered} with {document:?}"
        );
        assert_eq!(
            document["kind"],
            json!("Status"),
            "case {case:?}: a refusal is a Status object, got {document:?}"
        );
        assert_eq!(
            document["message"],
            json!(message),
            "case {case:?}: expected the sentence the API server words it in, got \
             {document:?}"
        );
        assert_eq!(
            document["reason"],
            json!(reason),
            "case {case:?}: expected the reason of that refusal, got {document:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: what a container reads is what its pod DECLARED — the values of a ConfigMap or
// downward API volume it mounts, readable at the path the mount makes them readable at,
// and the variables its `env` and `envFrom` sourced from those same objects. A volume
// FOLLOWS the object it was populated from, while the environment is bound once, when the
// container was started.
// ---------------------------------------------------------------------------

/// The ConfigMap the pod of these cases is populated out of, and the keys it holds.
const SOURCE_CONFIG_MAP: &str = "exec-sources";
const CONFIG_KEY: &str = "app.conf";
const CONFIG_VALUE: &str = "listen=8080;mode=first";
/// The same key once a client has PATCHED the ConfigMap, which is what a mounted volume
/// must then read.
const CONFIG_VALUE_PATCHED: &str = "listen=8080;mode=second";
const MODE_KEY: &str = "MODE";
const MODE_VALUE: &str = "canary";
const GREETING_KEY: &str = "greeting";
const GREETING_VALUE: &str = "hello";

/// The pod that mounts it, and the paths its container mounts each volume at.
const SOURCES_POD: &str = "exec-sources-reader";
const MOUNT_DIRECTORY: &str = "/etc/sources";
const CHOSEN_DIRECTORY: &str = "/etc/chosen";
const POD_INFO_DIRECTORY: &str = "/etc/podinfo";

/// One row of the sources table: the command the client runs inside the container and
/// what the container's own declarations make it write.
struct SourceRow {
    case: &'static str,
    command: Vec<String>,
    /// The whole of what the command writes on standard output, for a row whose output is
    /// exactly one value.
    output: Option<String>,
    /// What it must CONTAIN, for a row whose output is a listing whose order is the
    /// program's own.
    contains: Vec<String>,
}

/// Run `command` inside the container of [`SOURCES_POD`] and answer what it wrote on
/// standard output.
async fn written_by(config: &Kubeconfig, case: &str, command: &[&str]) -> String {
    let flags: Vec<(&str, &str)> = vec![("stdout", "true"), ("stderr", "true")];
    let target = exec_target(SOURCES_POD, Some(CONTAINER), command, &flags);
    let carried = exec(config, case, &target, PROTOCOL, None)
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case:?}: the command must be run, got the refusal {refusal:?}")
        });
    assert_eq!(
        carried.outcome["status"],
        json!("Success"),
        "case {case:?}: the command must succeed, got {:?} with {:?} on standard error",
        carried.outcome,
        carried.errors()
    );
    carried.output()
}

#[tokio::test]
async fn a_container_reads_the_objects_its_pod_declared() {
    let (_router, _engine, config) = cluster_with_an_addressed_node("exec-sources").await;
    let case = "the suite's own sources";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": SOURCE_CONFIG_MAP },
            "data": {
                CONFIG_KEY: CONFIG_VALUE,
                MODE_KEY: MODE_VALUE,
                GREETING_KEY: GREETING_VALUE,
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap must be created, got {created:?}"
    );
    // The pod: a container whose program is a server, so the pod stays Running and a
    // command can be run inside it — mounting the ConfigMap three ways (every key, one
    // key at a path the items choose, and one key at the mount path itself) beside a
    // volume of the pod's own fields, and sourcing its variables from the same objects.
    create_pod(
        &config,
        case,
        SOURCES_POD,
        json!({ "app": "exec-sources" }),
        json!({
            "restartPolicy": "Always",
            "volumes": [
                { "name": "sources", "configMap": { "name": SOURCE_CONFIG_MAP } },
                {
                    "name": "chosen",
                    "configMap": {
                        "name": SOURCE_CONFIG_MAP,
                        "items": [{ "key": CONFIG_KEY, "path": format!("nested/{CONFIG_KEY}") }],
                    },
                },
                {
                    "name": "podinfo",
                    "downwardAPI": {
                        "items": [{
                            "path": "name",
                            "fieldRef": { "fieldPath": "metadata.name" },
                        }],
                    },
                },
            ],
            "containers": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["httpd", "-f", "-p", "9091", "-h", "/www"],
                "env": [
                    { "name": "PLAIN", "value": "declared-here" },
                    {
                        "name": MODE_KEY,
                        "valueFrom": {
                            "configMapKeyRef": { "name": SOURCE_CONFIG_MAP, "key": MODE_KEY },
                        },
                    },
                    {
                        "name": "POD_NAME",
                        "valueFrom": { "fieldRef": { "fieldPath": "metadata.name" } },
                    },
                    {
                        "name": "POD_NAMESPACE",
                        "valueFrom": { "fieldRef": { "fieldPath": "metadata.namespace" } },
                    },
                ],
                "envFrom": [{
                    "prefix": "SITE_",
                    "configMapRef": { "name": SOURCE_CONFIG_MAP },
                }],
                "volumeMounts": [
                    { "name": "sources", "mountPath": MOUNT_DIRECTORY },
                    { "name": "chosen", "mountPath": CHOSEN_DIRECTORY },
                    { "name": "podinfo", "mountPath": POD_INFO_DIRECTORY },
                ],
            }],
        }),
    )
    .await;
    pod_until(&config, case, SOURCES_POD, "the pod to run", |read| {
        read.body["status"]["phase"] == json!("Running")
    })
    .await;

    // The rows differ along what the rule generalises over: which declaration the value
    // came from (a volume of every key, a volume of the key the items chose at the path
    // they named, a volume of the pod's own fields, a variable sourced from a key, a
    // variable sourced from a field, a literal variable, and every key as a variable
    // under the prefix the source states).
    let rows = vec![
        SourceRow {
            case: "the mounted value of a ConfigMap key",
            command: vec!["cat".into(), format!("{MOUNT_DIRECTORY}/{CONFIG_KEY}")],
            output: Some(CONFIG_VALUE.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "every key of the ConfigMap, as a file named by its key",
            command: vec!["ls".into(), "-1".into(), MOUNT_DIRECTORY.into()],
            output: None,
            contains: vec![
                CONFIG_KEY.to_string(),
                MODE_KEY.to_string(),
                GREETING_KEY.to_string(),
            ],
        },
        SourceRow {
            case: "only the key the items chose, at the path they named",
            command: vec![
                "cat".into(),
                format!("{CHOSEN_DIRECTORY}/nested/{CONFIG_KEY}"),
            ],
            output: Some(CONFIG_VALUE.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "a field of the pod, as the file a downward API item names",
            command: vec!["cat".into(), format!("{POD_INFO_DIRECTORY}/name")],
            output: Some(SOURCES_POD.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "a variable sourced from a key of the ConfigMap",
            command: vec!["sh".into(), "-c".into(), format!("printf '%s' \"${MODE_KEY}\"")],
            output: Some(MODE_VALUE.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "a variable sourced from the pod's own name",
            command: vec!["sh".into(), "-c".into(), "printf '%s' \"$POD_NAME\"".into()],
            output: Some(SOURCES_POD.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "a variable sourced from the namespace the pod runs in",
            command: vec![
                "sh".into(),
                "-c".into(),
                "printf '%s' \"$POD_NAMESPACE\"".into(),
            ],
            output: Some(NAMESPACE.to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "a variable the container declared a literal value for",
            command: vec!["sh".into(), "-c".into(), "printf '%s' \"$PLAIN\"".into()],
            output: Some("declared-here".to_string()),
            contains: Vec::new(),
        },
        SourceRow {
            case: "every key of the ConfigMap as a variable, under the stated prefix",
            command: vec![
                "sh".into(),
                "-c".into(),
                format!("printf '%s' \"$SITE_{GREETING_KEY}\""),
            ],
            output: Some(GREETING_VALUE.to_string()),
            contains: Vec::new(),
        },
    ];
    for row in &rows {
        let words: Vec<&str> = row.command.iter().map(String::as_str).collect();
        let written = written_by(&config, row.case, &words).await;
        if let Some(output) = &row.output {
            assert_eq!(
                written.trim_end(),
                output.as_str(),
                "case {:?}: expected {output:?}, got {written:?}",
                row.case
            );
        }
        for held in &row.contains {
            assert!(
                written.contains(held.as_str()),
                "case {:?}: expected {held:?} among what was written, got {written:?}",
                row.case
            );
        }
    }

    // A client PATCHES the ConfigMap: the volume the container mounts follows the object
    // it was populated from, while the variable the container was STARTED with keeps the
    // value it was bound to.
    let patched = dial_as(
        &config,
        "a patched ConfigMap",
        "PATCH",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps/{SOURCE_CONFIG_MAP}"),
        "application/merge-patch+json",
        Some(&json!({
            "data": { CONFIG_KEY: CONFIG_VALUE_PATCHED, MODE_KEY: "promoted" },
        })),
    )
    .await;
    assert_eq!(
        patched.status, 200,
        "case \"a patched ConfigMap\": the patch must be answered with the stored object, \
         got {patched:?}"
    );
    assert_eq!(
        patched.body["data"][CONFIG_KEY],
        json!(CONFIG_VALUE_PATCHED),
        "case \"a patched ConfigMap\": the patched key must read back, got {patched:?}"
    );
    assert_eq!(
        patched.body["data"][GREETING_KEY],
        json!(GREETING_VALUE),
        "case \"a patched ConfigMap\": a key the patch did not name must be left as it \
         was, got {patched:?}"
    );
    let mounted = written_by(
        &config,
        "the mounted value after the patch",
        &["cat", &format!("{MOUNT_DIRECTORY}/{CONFIG_KEY}")],
    )
    .await;
    assert_eq!(
        mounted.trim_end(),
        CONFIG_VALUE_PATCHED,
        "case \"the mounted value after the patch\": a mounted volume follows the object \
         it was populated from, got {mounted:?}"
    );
    let bound = written_by(
        &config,
        "the environment after the patch",
        &["sh", "-c", &format!("printf '%s' \"${MODE_KEY}\"")],
    )
    .await;
    assert_eq!(
        bound, MODE_VALUE,
        "case \"the environment after the patch\": a container's environment is bound \
         when it is started, so it must still read {MODE_VALUE:?}, got {bound:?}"
    );
}
