// SPDX-License-Identifier: CC0-1.0

//! QUIC connection ID encryption on a target group, end to end over the wire.
//!
//! One rule: `QuicCidEncryptionEnabled` is "specifies whether to enable QUIC connection ID
//! encryption for the target group. You can enable it only if the protocol is `QUIC` or
//! `TCP_QUIC` and the IP address type is `ipv4`. The default is `false`. … If you enable it,
//! Elastic Load Balancing creates a secret in your Amazon Web Services account that it manages
//! for you in Amazon Web Services Secrets Manager … Your targets read their keys from the
//! secret" (`smithy_query(query="doc",shape="CreateTargetGroupInput",
//! member="QuicCidEncryptionEnabled")`). So a target group that asks for it on a shape that
//! admits it reports `TargetGroup$QuicCidEncryption` — "the Amazon Resource Name (ARN) of the
//! secret that Elastic Load Balancing manages for you in Secrets Manager" at the `active`
//! status — a target group that asks for it on any other shape is refused the modelled
//! `InvalidConfigurationRequest` and stores nothing, and a target group that does not ask for
//! it reports no encryption at all.
//!
//! Amazon Web Services Secrets Manager is MOUNTED beside this service on the same engine,
//! because that service is the one that HOLDS the keys: the `SecretArn` a read of the target
//! group reports is read back here through Secrets Manager's own API — the very seam the
//! handler creates the secret over — so an ARN nothing holds fails these cases.
//!
//! Why: a client that enables the encryption and hands the reported ARN to its targets has
//! nothing to read the keys from if the control plane only echoes the member back, and a
//! client that asks for it on a target group that could never carry it is told so at create
//! time rather than when traffic arrives.
//!
//! The rows span what the rule generalises over: each protocol that admits the encryption and
//! protocols of the other two load balancer families, each value of
//! `TargetGroupIpAddressTypeEnum` and the member left unstated, and the setting stated on,
//! stated off and left unstated.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::{
    MANAGED_SECRET_NAME_PREFIX, QUIC_PROTOCOLS, SECRET_STATUS_ACTIVE,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::provisioning_loop::{action, call, first_text, p, Reply, REGION};
use crate::target_group_attributes_and_modification::unescaped;

/// The awsQuery code a pairing of members no target group can hold is refused with
/// (`smithy_query(query="operation",operation="CreateTargetGroup")`:
/// `InvalidConfigurationRequestException` carries `awsQueryError` code
/// `InvalidConfigurationRequest`), and the status it is answered under.
const INVALID_CONFIGURATION: &str = "InvalidConfigurationRequest";
const REFUSED_STATUS: u16 = 400;

/// The code a read of a target group nothing holds is refused with, which is what says a
/// refused create stored nothing.
const TARGET_GROUP_NOT_FOUND: &str = "TargetGroupNotFound";

/// How long the suite keeps LOOKING for a released secret to be gone before it calls the
/// release broken.
///
/// Secrets Manager removes a forcibly deleted secret with a background process, so the
/// removal is owed a short span after the delete rather than performed by it. Generous by
/// design: the suite polls for the condition and this only bounds how long a release that
/// never happens is waited for, so a loaded host cannot fail it.
const PURGE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the suite looks again while waiting for that removal.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The id the secret reports as the service that created it (`DescribeSecret$OwningService`,
/// "the ID of the service that created this secret"), which for this service is the first
/// label of its service principal.
const OWNING_SERVICE: &str = "elasticloadbalancing";

/// The VPC every target group below lives in. Target groups are not resolved against the
/// account's network here — that is the load balancer's own concern — so one id serves every
/// case.
const VPC: &str = "vpc-0123456789abcdef0";

/// The port every target group below receives traffic on: inside `Port`'s own `1..65535` range
/// and fixed by none of the protocols under test. The one protocol that fixes a port — "if the
/// protocol is GENEVE, the supported port is 6081" (`CreateTargetGroupInput$Port`) — is asked
/// for on that port, so the row under test is the encryption rule and not that one.
const PORT: &str = "443";
const GENEVE_PORT: &str = "6081";

// ---------------------------------------------------------------------------
// The emulator: this service plus the service that HOLDS the keys
// ---------------------------------------------------------------------------

/// This service and Amazon Web Services Secrets Manager over ONE shared engine, with a
/// callback into the same router, so the secret the handler creates is read back here through
/// the API a client reads it through.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// A Secrets Manager client over the in-process callback, signed as an ordinary caller of
    /// the account: what a client holding the reported ARN has, which is the point of reading
    /// the secret back through it.
    fn secrets(&self) -> aws_sdk_secretsmanager::Client {
        let config = aws_sdk_secretsmanager::Config::builder()
            .behavior_version(aws_sdk_secretsmanager::config::BehaviorVersion::latest())
            .region(aws_sdk_secretsmanager::config::Region::new(REGION))
            .endpoint_url(format!("https://secretsmanager.{REGION}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_secretsmanager::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_secretsmanager::Client::from_conf(config)
    }

    /// How many secrets the account holds, which is what says a create minted one and a
    /// refused create minted none.
    async fn secret_count(&self) -> usize {
        self.secrets()
            .list_secrets()
            .send()
            .await
            .expect("Secrets Manager answers the account's secrets")
            .secret_list()
            .len()
    }
}

/// One `CreateTargetGroup` over the wire: the shape of the target group, and whether it asks
/// for the encryption.
async fn create(
    emulator: &Emulator,
    name: &str,
    protocol: &str,
    ip_address_type: Option<&str>,
    enabled: Option<&str>,
) -> Reply {
    create_on_port(emulator, name, protocol, PORT, ip_address_type, enabled).await
}

/// The same create on a stated port, for a protocol that fixes which port it may carry.
async fn create_on_port(
    emulator: &Emulator,
    name: &str,
    protocol: &str,
    port: &str,
    ip_address_type: Option<&str>,
    enabled: Option<&str>,
) -> Reply {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", protocol));
    form.push(p("Port", port));
    form.push(p("VpcId", VPC));
    form.push(p("TargetType", "ip"));
    if let Some(ip_address_type) = ip_address_type {
        form.push(p("IpAddressType", ip_address_type));
    }
    if let Some(enabled) = enabled {
        form.push(p("QuicCidEncryptionEnabled", enabled));
    }
    call(&emulator.router, &form).await
}

/// One `DescribeTargetGroups` by name.
async fn describe(emulator: &Emulator, name: &str) -> Reply {
    let mut form = action("DescribeTargetGroups");
    form.push(p("Names.member.1", name));
    call(&emulator.router, &form).await
}

/// The `<QuicCidEncryption>` block of a reply, or `None` when the target group reports none —
/// "this appears only if QUIC connection ID encryption is enabled for the target group"
/// (`TargetGroup$QuicCidEncryption`).
fn reported_encryption(reply: &Reply) -> Option<(String, String)> {
    let block = first_text(&reply.body, "QuicCidEncryption")?;
    Some((
        first_text(&block, "SecretArn").unwrap_or_default(),
        first_text(&block, "SecretStatus").unwrap_or_default(),
    ))
}

/// One row of the table: the case, the shape of the target group, whether it asks for the
/// encryption, and whether it then has it.
struct Row {
    case: &'static str,
    protocol: &'static str,
    ip_address_type: Option<&'static str>,
    enabled: Option<&'static str>,
    encrypted: bool,
}

const ADMITTED: &[Row] = &[
    Row {
        case: "QUIC with no IP address type stated, which defaults to ipv4",
        protocol: "QUIC",
        ip_address_type: None,
        enabled: Some("true"),
        encrypted: true,
    },
    Row {
        case: "QUIC over ipv4",
        protocol: "QUIC",
        ip_address_type: Some("ipv4"),
        enabled: Some("true"),
        encrypted: true,
    },
    Row {
        case: "TCP_QUIC over ipv4",
        protocol: "TCP_QUIC",
        ip_address_type: Some("ipv4"),
        enabled: Some("true"),
        encrypted: true,
    },
    Row {
        case: "QUIC with the member stated off",
        protocol: "QUIC",
        ip_address_type: Some("ipv4"),
        enabled: Some("false"),
        encrypted: false,
    },
    Row {
        case: "QUIC with the member left unstated, which defaults to false",
        protocol: "QUIC",
        ip_address_type: Some("ipv4"),
        enabled: None,
        encrypted: false,
    },
    Row {
        case: "QUIC over ipv6 with the member left unstated",
        protocol: "QUIC",
        ip_address_type: Some("ipv6"),
        enabled: None,
        encrypted: false,
    },
    Row {
        case: "TCP, which admits no encryption and asks for none",
        protocol: "TCP",
        ip_address_type: Some("ipv4"),
        enabled: Some("false"),
        encrypted: false,
    },
];

/// A target group that asks for the encryption on a shape that admits it reports the secret
/// Secrets Manager holds its keys in, and one that does not ask for it reports no encryption
/// and has no secret minted for it.
#[tokio::test]
async fn an_encrypted_target_group_reports_a_secret_that_holds_its_keys() {
    let emulator = Emulator::new();
    let mut minted = 0usize;

    for (index, row) in ADMITTED.iter().enumerate() {
        let case = row.case;
        let name = format!("quic-cid-{index}");
        let created = create(
            &emulator,
            &name,
            row.protocol,
            row.ip_address_type,
            row.enabled,
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got {} body {}",
            created.status, created.body
        );

        let reported = reported_encryption(&created);
        if !row.encrypted {
            assert!(
                reported.is_none(),
                "case {case:?}: expected no encryption reported, got {reported:?}"
            );
            let read = describe(&emulator, &name).await;
            assert!(
                reported_encryption(&read).is_none(),
                "case {case:?}: expected a later read to report none either, got body {}",
                read.body
            );
            let held = emulator.secret_count().await;
            assert_eq!(
                held, minted,
                "case {case:?}: expected no secret minted, got {held} held"
            );
            continue;
        }

        let Some((secret_arn, status)) = reported else {
            panic!("case {case:?}: expected an encryption block in {}", created.body);
        };
        assert_eq!(
            status, SECRET_STATUS_ACTIVE,
            "case {case:?}: expected the secret reported at {SECRET_STATUS_ACTIVE}, got {status:?}"
        );
        // The ARN a read of the target group reports is the SAME one, so a client that read it
        // once goes on reading the keys at it.
        let read = describe(&emulator, &name).await;
        assert_eq!(
            reported_encryption(&read),
            Some((secret_arn.clone(), SECRET_STATUS_ACTIVE.to_string())),
            "case {case:?}: expected the stored secret to be reported, got body {}",
            read.body
        );

        // The service that OWNS the secret resolves that ARN, reports this service as its
        // owner, and holds it under the name no caller could have created.
        let secret = emulator
            .secrets()
            .describe_secret()
            .secret_id(&secret_arn)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: Secrets Manager holds no {secret_arn}: {error}")
            });
        assert_eq!(
            (secret.arn(), secret.owning_service()),
            (Some(secret_arn.as_str()), Some(OWNING_SERVICE)),
            "case {case:?}: expected the reported ARN owned by {OWNING_SERVICE}, got {secret:?}"
        );
        assert!(
            secret
                .name()
                .is_some_and(|name| name.starts_with(MANAGED_SECRET_NAME_PREFIX)),
            "case {case:?}: expected a name under {MANAGED_SECRET_NAME_PREFIX}, got {:?}",
            secret.name()
        );

        // And the secret really holds key material: what a target reads at that ARN.
        let value = emulator
            .secrets()
            .get_secret_value()
            .secret_id(&secret_arn)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: no value held at {secret_arn}: {error}")
            });
        let document: serde_json::Value =
            serde_json::from_str(value.secret_string().unwrap_or_default()).unwrap_or_else(
                |error| panic!("case {case:?}: the secret holds no key document: {error}"),
            );
        for member in ["KeyId", "Key"] {
            let held = document[member].as_str().unwrap_or_default();
            assert!(
                !held.is_empty() && held.chars().all(|c| c.is_ascii_hexdigit()),
                "case {case:?}: expected {member} key material, got {held:?}"
            );
        }

        minted += 1;
        let held = emulator.secret_count().await;
        assert_eq!(
            held, minted,
            "case {case:?}: expected one secret per encrypted target group, got {held} held"
        );
    }
}

/// One row of the refusal table: the case, the shape asked for, and the sentence the service
/// states.
struct Refused {
    case: &'static str,
    protocol: &'static str,
    port: &'static str,
    ip_address_type: Option<&'static str>,
    message: &'static str,
}

/// The two sentences the rule is stated with, written out here rather than read from the crate
/// so the WORDING is under test and not only its propagation.
const WRONG_PROTOCOL: &str = "QUIC connection ID encryption can only be enabled for target \
                              groups with the QUIC or TCP_QUIC protocol";
const WRONG_ADDRESS_TYPE: &str = "QUIC connection ID encryption can only be enabled for target \
                                  groups with the ipv4 IP address type";

const REFUSED: &[Refused] = &[
    Refused {
        case: "a Network Load Balancer protocol that is not a QUIC one",
        protocol: "TCP",
        port: PORT,
        ip_address_type: Some("ipv4"),
        message: WRONG_PROTOCOL,
    },
    Refused {
        case: "an Application Load Balancer protocol",
        protocol: "HTTP",
        port: PORT,
        ip_address_type: Some("ipv4"),
        message: WRONG_PROTOCOL,
    },
    Refused {
        case: "a Gateway Load Balancer protocol",
        protocol: "GENEVE",
        port: GENEVE_PORT,
        ip_address_type: Some("ipv4"),
        message: WRONG_PROTOCOL,
    },
    Refused {
        case: "a QUIC protocol over ipv6",
        protocol: "QUIC",
        port: PORT,
        ip_address_type: Some("ipv6"),
        message: WRONG_ADDRESS_TYPE,
    },
    Refused {
        case: "the other QUIC protocol over ipv6",
        protocol: "TCP_QUIC",
        port: PORT,
        ip_address_type: Some("ipv6"),
        message: WRONG_ADDRESS_TYPE,
    },
];

/// A create that asks for the encryption on a target group that cannot carry it is refused the
/// modelled `InvalidConfigurationRequest` stating the rule, and leaves neither a target group
/// nor a secret behind.
#[tokio::test]
async fn a_target_group_that_cannot_carry_the_encryption_is_refused() {
    let emulator = Emulator::new();

    for (index, row) in REFUSED.iter().enumerate() {
        let case = row.case;
        let name = format!("quic-cid-refused-{index}");
        let created = create_on_port(
            &emulator,
            &name,
            row.protocol,
            row.port,
            row.ip_address_type,
            Some("true"),
        )
        .await;
        assert_eq!(
            (created.status, created.error_code().as_str()),
            (REFUSED_STATUS, INVALID_CONFIGURATION),
            "case {case:?}: expected {REFUSED_STATUS} {INVALID_CONFIGURATION}, got {} body {}",
            created.status,
            created.body
        );
        let stated = created
            .text("Message")
            .map(|text| unescaped(&text))
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", created.body));
        assert_eq!(
            stated, row.message,
            "case {case:?}: expected {:?}, got {stated:?}",
            row.message
        );
        // A refused create stores nothing and mints nothing.
        let read = describe(&emulator, &name).await;
        assert_eq!(
            (read.status, read.error_code().as_str()),
            (REFUSED_STATUS, TARGET_GROUP_NOT_FOUND),
            "case {case:?}: a refused create must store no target group, got {} body {}",
            read.status,
            read.body
        );
        let held = emulator.secret_count().await;
        assert_eq!(
            held, 0,
            "case {case:?}: a refused create must mint no secret, got {held} held"
        );
    }
}

/// The secret is the SERVICE's for as long as the target group lives: a caller cannot delete
/// it, an idempotent repeat of the create mints no second one, and deleting the target group
/// releases it — so nothing is left behind holding keys nothing can reach.
#[tokio::test]
async fn the_secret_belongs_to_the_target_group_for_its_whole_life() {
    let emulator = Emulator::new();
    let name = "quic-cid-lifecycle";

    let created = create(&emulator, name, QUIC_PROTOCOLS[0], Some("ipv4"), Some("true")).await;
    assert_eq!(
        created.status, 200,
        "case \"the create\": expected it to be served, got {} body {}",
        created.status, created.body
    );
    let (secret_arn, _) = reported_encryption(&created)
        .unwrap_or_else(|| panic!("case \"the create\": no encryption in {}", created.body));

    // "This operation is idempotent … if you attempt to create multiple target groups with the
    // same settings, each call succeeds": the repeat answers with the stored target group, so
    // it reports the same secret and mints no second one.
    let repeated = create(&emulator, name, QUIC_PROTOCOLS[0], Some("ipv4"), Some("true")).await;
    assert_eq!(
        (repeated.status, reported_encryption(&repeated)),
        (
            200,
            Some((secret_arn.clone(), SECRET_STATUS_ACTIVE.to_string()))
        ),
        "case \"an identical repeat\": expected the stored secret reported again, got body {}",
        repeated.body
    );
    let held = emulator.secret_count().await;
    assert_eq!(
        held, 1,
        "case \"an identical repeat\": expected the one secret, got {held} held"
    );

    // A repeat that asks for the same name WITHOUT the encryption asks for a target group with
    // other settings, which is the modelled duplicate-name refusal.
    let differing = create(&emulator, name, QUIC_PROTOCOLS[0], Some("ipv4"), None).await;
    assert_eq!(
        (differing.status, differing.error_code().as_str()),
        (REFUSED_STATUS, "DuplicateTargetGroupName"),
        "case \"a repeat without the encryption\": expected the duplicate-name refusal, got {} \
         body {}",
        differing.status,
        differing.body
    );

    // The secret is this service's own, so a caller's own delete of it is refused and the keys
    // stay readable.
    let refused = emulator
        .secrets()
        .delete_secret()
        .secret_id(&secret_arn)
        .send()
        .await;
    assert!(
        refused.is_err(),
        "case \"a caller deleting the secret\": expected a refusal, got {refused:?}"
    );
    assert!(
        emulator
            .secrets()
            .describe_secret()
            .secret_id(&secret_arn)
            .send()
            .await
            .is_ok(),
        "case \"a caller deleting the secret\": expected the secret to stay"
    );

    // Deleting the target group releases it: the keys it handed its targets can no longer be
    // read, and the secret that held them leaves service — "Secrets Manager performs the
    // actual deletion with an asynchronous background process, so there might be a short
    // delay before the secret is permanently deleted", so the removal is waited for by
    // LOOKING for it rather than by sleeping a span.
    let mut form = action("DeleteTargetGroup");
    let arn = created
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case \"the delete\": no ARN in {}", created.body));
    form.push(p("TargetGroupArn", &arn));
    let deleted = call(&emulator.router, &form).await;
    assert_eq!(
        deleted.status, 200,
        "case \"the delete\": expected it to be served, got {} body {}",
        deleted.status, deleted.body
    );
    let readable = emulator
        .secrets()
        .get_secret_value()
        .secret_id(&secret_arn)
        .send()
        .await;
    assert!(
        readable.is_err(),
        "case \"the delete\": expected the keys to be unreadable, got {readable:?}"
    );
    let deadline = Instant::now() + PURGE_DEADLINE;
    loop {
        let resolved = emulator
            .secrets()
            .describe_secret()
            .secret_id(&secret_arn)
            .send()
            .await;
        if resolved.is_err() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"the delete\": expected the secret purged, got {resolved:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    let held = emulator.secret_count().await;
    assert_eq!(
        held, 0,
        "case \"the delete\": expected no secret left behind, got {held} held"
    );
}
