// SPDX-License-Identifier: CC0-1.0

//! What V2 LOGGING delivers on the emulator a customer STARTS — the built binary, on its own
//! port, over HTTPS, with every control-plane call signed as an SDK signs it, and with the
//! device's MQTT session opened on the address `DescribeEndpoint` published.
//!
//! The rule this suite pins, one level above the recorded case:
//!
//! > `SetV2LoggingOptions` "sets the logging options for the V2 logging service", and from the
//! > moment it is accepted every event the message broker serves for a session is DELIVERED as
//! > one entry into the service-owned CloudWatch Logs group `AWSIotLogsV2` — naming the client
//! > id of the session, the outcome, the certificate this account identifies that session's
//! > device by and the topic the event is about — while `disableAllLogs` suppresses every entry
//! > whatever level is configured, so the same options with that switch set deliver nothing and
//! > with it clear deliver again.
//!
//! The sibling suite
//! ([`crate::iot_v2_logging_delivers_broker_session_entries`]) pins that rule over the whole
//! table of levels, events and identities it generalises over, in process. What only THIS suite
//! can pin is that it holds on the STARTED emulator: the delivery is an in-process hop into
//! CloudWatch Logs made from a socket the core owns, under the front door's own request
//! authentication and over the published TLS certificate — so a delivery that is made in
//! process and not on the started binary is a failure a test reports rather than one only a
//! client sees. Every leg reads the outcome back through the reader a client of AWS uses:
//! `FilterLogEvents` on the group, narrowed by time and by a filter pattern naming the
//! session's client id.
//!
//! The rows differ along what the rule generalises over: whether all logs are disabled (the
//! three legs of the recorded contrast), and the event each entry is about (the connect that
//! opened the session and the publication it took). The device's session is a REAL MQTT 3.1.1
//! connection to the published address, opened with TLS as a device of AWS IoT opens one and
//! spoken with the codec the broker itself reads the protocol with.
//!
//! The negative leg waits on no clock: after the suppressed session the suite configures
//! logging again and runs one more session, and that session's entries arriving is the
//! condition that says every earlier delivery has been made.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::BytesMut;
use serde_json::{json, Value};

use crate::started_emulator::Started as StartedEmulator;
// The MQTT codec the broker itself reads and writes the protocol with, reached through the
// service whose operations report on the sessions it holds: the device below speaks the wire a
// client library speaks rather than laying packets out by hand.
use service_com_amazonaws_iotdataplane_iotmoonrakerservice::state::iot_mqtt_broker::mqttbytes::{
    self, v4, QoS,
};

/// The Region every call below is signed for; the account's logging options are account-wide,
/// so no assertion depends on it.
const REGION: &str = "us-west-2";

/// The service-owned CloudWatch Logs group AWS IoT delivers V2 log entries into.
const V2_LOG_GROUP: &str = "AWSIotLogsV2";

/// The AWS-managed policy an account attaches to the role it lets AWS IoT write its logs as,
/// which is the role `SetV2LoggingOptions` is given — the policy AWS publishes for exactly
/// that, and the one the recorded flow attaches.
const LOGGING_POLICY: &str = "arn:aws:iam::aws:policy/service-role/AWSIoTLogging";

/// The IAM API version an awsQuery call names.
const IAM_VERSION: &str = "2010-05-08";

/// The `eventType` of each broker event an entry is about, as AWS IoT names them.
const CONNECT_EVENT: &str = "Connect";
/// See [`CONNECT_EVENT`].
const PUBLISH_IN_EVENT: &str = "Publish-In";

/// How long the suite waits for a CONDITION of the flow to hold (an entry a delivery puts in
/// the group), and how often it looks meanwhile. Generous: what is asserted is that the
/// condition holds at all, never how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The started emulator, with the call shapes this flow is driven through on top of the shared
/// harness: the spawn, the trusted certificate, the published key pair, the signing and the log
/// are that harness's ([`StartedEmulator`]), reached through this wrapper's `Deref`.
struct Started(StartedEmulator);

impl std::ops::Deref for Started {
    type Target = StartedEmulator;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Started {
    fn start() -> Self {
        Self(StartedEmulator::start("emulator-iot-v2-logging"))
    }

    /// One signed call on the emulator's front door, in the Region this suite's client is
    /// configured for, answered with its status and the text it answered with.
    fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        payload: Vec<u8>,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let authority = format!("127.0.0.1:{}", self.port());
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{authority}{path}"))
            .header("host", host.as_str());
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&payload));
        request = request.header("x-amz-content-sha256", digest);
        let request = request.body(payload).expect("a well-formed request");
        let signed = self.signed(request, signing_name, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .expect("the emulator answers");
        let status = response.status().as_u16();
        (status, response.text().unwrap_or_default())
    }

    /// The same call, answered as the JSON document it carried — `Value::Null` for an empty
    /// body, and the text itself for an answer that is no JSON document.
    fn json_call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        payload: Vec<u8>,
    ) -> (u16, Value) {
        let (status, text) = self.call(signing_name, method, path, headers, payload);
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, parsed)
    }

    /// One IoT control-plane call, which is `restJson1` under the `iot` signing name.
    fn iot(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let headers: &[(&str, &str)] = if body.is_some() {
            &[("content-type", "application/json")]
        } else {
            &[]
        };
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        self.json_call("iot", method, path, headers, payload)
    }

    /// One IAM call over its awsQuery wire, answered with its status and XML text.
    fn iam(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version={IAM_VERSION}");
        for (key, value) in params {
            body.push('&');
            body.push_str(&crate::query_wire::form_encode(key));
            body.push('=');
            body.push_str(&crate::query_wire::form_encode(value));
        }
        self.call(
            "iam",
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        )
    }

    /// The ROLE AWS IoT writes the account's logs as: one trusted by `iot.amazonaws.com` and
    /// carrying the AWS-managed logging policy, confirmed as attached — the identity the
    /// recorded flow hands `SetV2LoggingOptions`. Answered as its ARN.
    fn given_logging_role(&self, case: &str, role_name: &str) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "iot.amazonaws.com" },
                "Action": "sts:AssumeRole",
            }],
        });
        let (status, created) = self.iam(
            "CreateRole",
            &[
                ("RoleName", role_name),
                ("AssumeRolePolicyDocument", &trust.to_string()),
            ],
        );
        assert_eq!(
            status, 200,
            "case {case:?}: CreateRole {role_name} must answer 200, got {status} with {created}"
        );
        let role_arn = crate::query_wire::element(&created, "Arn");
        let (status, attached) = self.iam(
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", LOGGING_POLICY)],
        );
        assert_eq!(
            status, 200,
            "case {case:?}: AttachRolePolicy {LOGGING_POLICY} must answer 200, got {status} with \
             {attached}"
        );
        let (status, listed) = self.iam("ListAttachedRolePolicies", &[("RoleName", role_name)]);
        assert_eq!(
            status, 200,
            "case {case:?}: ListAttachedRolePolicies must answer 200, got {status} with {listed}"
        );
        assert!(
            listed.contains(LOGGING_POLICY),
            "case {case:?}: expected {LOGGING_POLICY} attached to {role_name}, got {listed}"
        );
        role_arn
    }

    /// One Amazon CloudWatch Logs call over its own `awsJson1_1` wire.
    fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.json_call(
            "logs",
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", &format!("Logs_20140328.{operation}")),
            ],
            body.to_string().into_bytes(),
        )
    }

    /// `POST /v2LoggingOptions`: the call that configures V2 logging.
    fn set_v2_logging_options(&self, case: &str, options: &Value) {
        let (status, answered) = self.iot("POST", "/v2LoggingOptions", Some(options));
        assert_eq!(
            status, 200,
            "case {case:?}: SetV2LoggingOptions({options}) must answer 200, got {status} with \
             {answered}"
        );
    }

    /// `GET /v2LoggingOptions`: what the account's configured options read back as.
    fn get_v2_logging_options(&self, case: &str) -> Value {
        let (status, answered) = self.iot("GET", "/v2LoggingOptions", None);
        assert_eq!(
            status, 200,
            "case {case:?}: GetV2LoggingOptions must answer 200, got {status} with {answered}"
        );
        answered
    }

    /// `POST /keys-and-certificate?setAsActive=true`: the X.509 identity AWS IoT issues for a
    /// device, as its `(certificateId, certificateArn)`.
    fn create_keys_and_certificate(&self, case: &str) -> (String, String) {
        let (status, issued) = self.iot("POST", "/keys-and-certificate?setAsActive=true", None);
        assert_eq!(
            status, 200,
            "case {case:?}: CreateKeysAndCertificate must answer 200, got {status} with {issued}"
        );
        let member = |name: &str| {
            issued
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no {name} in {issued}"))
                .to_string()
        };
        (member("certificateId"), member("certificateArn"))
    }

    /// `POST /policies/{policyName}` then `PUT /target-policies/{policyName}`: the policy that
    /// lets `principal` connect, which is what makes that certificate the one this account
    /// authorizes for the sessions below.
    fn given_connect_policy(&self, case: &str, policy_name: &str, principal: &str) {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["iot:Connect", "iot:Publish", "iot:Subscribe", "iot:Receive"],
                "Resource": ["*"],
            }],
        });
        let (status, answered) = self.iot(
            "POST",
            &format!("/policies/{policy_name}"),
            Some(&json!({ "policyDocument": document.to_string() })),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePolicy {policy_name} must answer 200, got {status} with \
             {answered}"
        );
        let (status, answered) = self.iot(
            "PUT",
            &format!("/target-policies/{policy_name}"),
            Some(&json!({ "target": principal })),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: AttachPolicy {policy_name} must answer 200, got {status} with \
             {answered}"
        );
    }

    /// `GET /endpoint?endpointType=iot:Data-ATS`: the address a device opens its MQTT connection
    /// to, which this call creates.
    fn data_endpoint(&self) -> String {
        let (status, answered) = self.iot("GET", "/endpoint?endpointType=iot%3AData-ATS", None);
        assert_eq!(
            status, 200,
            "setup: DescribeEndpoint must answer 200, got {status} with {answered}"
        );
        answered
            .get("endpointAddress")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("setup: no endpointAddress in {answered}"))
            .to_string()
    }

    /// The entries the group holds about `client_id` from `start_millis` on, as the reader a
    /// client of AWS uses finds them: the GROUP narrowed by time and by a filter pattern naming
    /// that client id as a quoted string (`FilterLogEvents$filterPattern`).
    fn entries_filtered_for(&self, client_id: &str, start_millis: i64) -> Vec<Value> {
        let (status, answered) = self.logs(
            "FilterLogEvents",
            &json!({
                "logGroupName": V2_LOG_GROUP,
                "startTime": start_millis,
                "filterPattern": format!("\"{client_id}\""),
            }),
        );
        if status != 200 {
            return Vec::new();
        }
        answered
            .get("events")
            .and_then(Value::as_array)
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| event.get("message").and_then(Value::as_str))
                    .map(|message| serde_json::from_str(message).unwrap_or(Value::Null))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Wait until such a reader is handed an entry of `event_type` about `client_id`, answering
    /// with it — the condition a delivery brings about, looked for again until
    /// [`SETTLE_DEADLINE`] passes.
    fn await_entry(
        &self,
        case: &str,
        client_id: &str,
        start_millis: i64,
        event_type: &str,
    ) -> Value {
        let giving_up_at = Instant::now() + SETTLE_DEADLINE;
        let mut seen = Vec::new();
        while Instant::now() < giving_up_at {
            seen = self.entries_filtered_for(client_id, start_millis);
            if let Some(entry) = seen
                .iter()
                .find(|entry| entry.get("eventType").and_then(Value::as_str) == Some(event_type))
            {
                return entry.clone();
            }
            std::thread::sleep(LOOK_INTERVAL);
        }
        panic!(
            "case {case:?}: no {event_type} entry for {client_id} was ever found in \
             {V2_LOG_GROUP}; that reader was handed {seen:?}. The emulator's log:\n{}",
            self.log()
        );
    }
}

/// The TLS connection a device of this endpoint speaks MQTT inside.
type EncryptedConnection = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

/// One whole session, opened the way a device of AWS IoT opens one: TLS on the address
/// `DescribeEndpoint` published, with MQTT 3.1.1 spoken inside it — connect, publish once at
/// QoS 1, hang up.
///
/// The handshake is the core's and requests no client certificate, so the certificate a device
/// holds changes no byte of the exchange: the principal an entry names is the one this
/// account's own records identify the session by.
fn one_session(trust: &rustls::ClientConfig, address: &str, client_id: &str, topic: &str) {
    session(trust, address, client_id, topic)
        .unwrap_or_else(|error| panic!("device {client_id} at {address}: {error}"));
}

/// Run that session, answering with what went wrong where it did not complete.
fn session(
    trust: &rustls::ClientConfig,
    address: &str,
    client_id: &str,
    topic: &str,
) -> Result<(), String> {
    // The port the published address names, on the LOOPBACK interface this emulator's
    // listeners are bound on — which is the only address this session dials.
    let port = loopback_port(address)?;
    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("the published address must accept a connection: {error}"))?;
    // A deadline on the socket, so a broker that answers nothing ends this session instead of
    // holding the thread: it bounds a FAILURE and nothing a passing case waits for.
    socket
        .set_read_timeout(Some(SETTLE_DEADLINE))
        .map_err(|error| format!("the connection takes a read deadline: {error}"))?;
    // A client handed an ADDRESS asks for no server name, which is what dialling a `host:port`
    // sends — and the certificate the emulator published covers that address.
    let endpoint = rustls::pki_types::ServerName::IpAddress(
        IpAddr::V4(Ipv4Addr::LOCALHOST).into(),
    );
    let encrypting = rustls::ClientConnection::new(Arc::new(trust.clone()), endpoint)
        .map_err(|error| format!("the encrypted client is built: {error}"))?;
    let mut stream = EncryptedConnection::new(encrypting, socket);
    let mut connect = v4::Connect::new(client_id.to_string());
    connect.clean_session = true;
    connect.keep_alive = 60;
    write_packet(&mut stream, |buffer| connect.write(buffer))?;
    let mut buffered = BytesMut::new();
    match read_packet(&mut stream, &mut buffered)? {
        v4::Packet::ConnAck(connack) if connack.code == v4::ConnectReturnCode::Success => {}
        answered => {
            return Err(format!(
                "expected the broker to accept the CONNECT, got {answered:?}"
            ))
        }
    }
    let mut publish = v4::Publish::new(topic, QoS::AtLeastOnce, b"{\"temperature\":21}".to_vec());
    publish.pkid = 2;
    write_packet(&mut stream, |buffer| publish.write(buffer))?;
    match read_packet(&mut stream, &mut buffered)? {
        v4::Packet::PubAck(_) => {}
        answered => {
            return Err(format!(
                "expected the PUBACK of the publication, got {answered:?}"
            ))
        }
    }
    write_packet(&mut stream, |buffer| v4::Disconnect.write(buffer))?;
    let _ = stream.sock.shutdown(std::net::Shutdown::Both);
    Ok(())
}

/// Write one packet, rendered by the codec, inside the encrypted connection.
fn write_packet<Render>(stream: &mut EncryptedConnection, render: Render) -> Result<(), String>
where
    Render: FnOnce(&mut BytesMut) -> Result<usize, mqttbytes::Error>,
{
    let mut rendered = BytesMut::new();
    render(&mut rendered).map_err(|error| format!("the packet renders: {error}"))?;
    stream
        .write_all(&rendered)
        .map_err(|error| format!("the session takes it: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("the session is flushed: {error}"))
}

/// Read one packet the broker wrote inside the encrypted connection.
fn read_packet(
    stream: &mut EncryptedConnection,
    buffered: &mut BytesMut,
) -> Result<v4::Packet, String> {
    loop {
        match v4::read(buffered, 256 * 1024) {
            Ok(packet) => return Ok(packet),
            Err(mqttbytes::Error::InsufficientBytes(_)) => {}
            Err(error) => return Err(format!("the broker wrote no packet: {error}")),
        }
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk) {
            Ok(0) => return Err("the broker closed the connection".to_string()),
            Ok(read) => buffered.extend_from_slice(&chunk[..read]),
            Err(error) => return Err(format!("reading the session failed: {error}")),
        }
    }
}

/// The PORT a published address names, checked to be on the loopback interface this emulator's
/// listeners are bound on — the one interface a session of this suite dials.
fn loopback_port(address: &str) -> Result<u16, String> {
    let (host, port) = address
        .rsplit_once(':')
        .ok_or_else(|| format!("the published address {address:?} names no port"))?;
    if host != Ipv4Addr::LOCALHOST.to_string() {
        return Err(format!(
            "expected the published address on the loopback interface, got {address:?}"
        ));
    }
    port.parse()
        .map_err(|error| format!("the published address {address:?} names no port: {error}"))
}

/// The account's options as `SetV2LoggingOptions` takes them: the logging role, the default
/// level and whether all logs are disabled.
fn options(role_arn: &str, level: &str, disable_all_logs: bool) -> Value {
    json!({
        "roleArn": role_arn,
        "defaultLogLevel": level,
        "disableAllLogs": disable_all_logs,
    })
}

/// `at` in milliseconds since the Unix epoch, which is the instant a log event carries.
fn epoch_millis(at: SystemTime) -> i64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// RULE: on the started emulator, a configured account's broker sessions are delivered into the
/// service-owned group — naming the client id, the outcome, the certificate the account
/// identifies the device by and the topic published on — `disableAllLogs` suspends every entry,
/// and clearing it delivers an identical session again.
#[test]
fn a_started_emulators_broker_delivers_its_session_events_and_the_switch_suspends_them() {
    let emulator = Started::start();
    let trust = crate::cfn_deployed_pipeline_on_a_started_emulator::trusting_tls(
        &emulator.file("ca.pem"),
    );

    let case = "defaultLogLevel=DEBUG, disableAllLogs=false";
    // The identity IoT writes the account's logs as, built the way the recorded flow builds it.
    let role_arn = emulator.given_logging_role(case, "iot-v2-logging-role");
    emulator.set_v2_logging_options(case, &options(&role_arn, "DEBUG", false));
    let configured = emulator.get_v2_logging_options(case);
    assert_eq!(
        (
            configured.get("roleArn").and_then(Value::as_str),
            configured.get("defaultLogLevel").and_then(Value::as_str),
            configured.get("disableAllLogs").and_then(Value::as_bool),
        ),
        (Some(role_arn.as_str()), Some("DEBUG"), Some(false)),
        "case {case:?}: expected the options to read back as set, got {configured}"
    );

    // The device's IDENTITY: one certificate of this account, carrying a policy that lets it
    // connect — so every session below is the same device, which is what makes the principal
    // the three legs compare the same value.
    let (certificate_id, certificate_arn) = emulator.create_keys_and_certificate(case);
    emulator.given_connect_policy(case, "v2-logging-device-policy", &certificate_arn);

    // The address the device dials, which this call creates.
    let address = emulator.data_endpoint();
    let delivered_client = "started-v2-logging-device";
    let topic = "v2logging/started/sensor-1/telemetry";
    let from = epoch_millis(SystemTime::now()) - 1;
    one_session(&trust, &address, delivered_client, topic);

    let connect = emulator.await_entry(case, delivered_client, from, CONNECT_EVENT);
    assert_eq!(
        (
            connect.get("clientId").and_then(Value::as_str),
            connect.get("status").and_then(Value::as_str),
            connect.get("principalId").and_then(Value::as_str),
            connect.get("protocol").and_then(Value::as_str),
            connect.get("accountId").and_then(Value::as_str),
        ),
        (
            Some(delivered_client),
            Some("Success"),
            Some(certificate_id.as_str()),
            Some("MQTT"),
            Some(engine::emulator_account_id()),
        ),
        "case {case:?}: expected the connect of the session this account's certificate opened, \
         got {connect}"
    );
    let published = emulator.await_entry(case, delivered_client, from, PUBLISH_IN_EVENT);
    assert_eq!(
        (
            published.get("clientId").and_then(Value::as_str),
            published.get("topicName").and_then(Value::as_str),
        ),
        (Some(delivered_client), Some(topic)),
        "case {case:?}: expected the publication's own topic, got {published}"
    );

    // With the switch SET — the same role and level in every other member — a fresh session is
    // delivered nothing.
    let suppressed_case = "the same options with disableAllLogs=true";
    emulator.set_v2_logging_options(suppressed_case, &options(&role_arn, "DEBUG", true));
    let suppressed_client = "started-v2-logging-device-suppressed";
    one_session(&trust, &address, suppressed_client, topic);

    // With the switch CLEARED again, an identical session is delivered again under the SAME
    // principal — and those entries arriving is the condition that says every delivery the
    // suppressed session could have owed has been made, so the negative leg waits on no clock.
    let restored_case = "an identical session once disableAllLogs is cleared";
    emulator.set_v2_logging_options(restored_case, &options(&role_arn, "DEBUG", false));
    let restored_client = "started-v2-logging-device-restored";
    one_session(&trust, &address, restored_client, topic);
    let restored = emulator.await_entry(restored_case, restored_client, from, CONNECT_EVENT);
    assert_eq!(
        (
            restored.get("clientId").and_then(Value::as_str),
            restored.get("principalId").and_then(Value::as_str),
        ),
        (Some(restored_client), Some(certificate_id.as_str())),
        "case {restored_case:?}: expected the same account's certificate to name the session, \
         got {restored}"
    );

    let suppressed = emulator.entries_filtered_for(suppressed_client, from);
    assert!(
        suppressed.is_empty(),
        "case {suppressed_case:?}: expected nothing delivered about it, got {suppressed:?}"
    );
}
