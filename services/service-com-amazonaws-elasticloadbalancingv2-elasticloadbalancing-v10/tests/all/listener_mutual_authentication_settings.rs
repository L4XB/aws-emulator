// SPDX-License-Identifier: CC0-1.0

//! The SETTINGS a listener's mutual authentication configuration carries, driven over the
//! wire exactly as a client drives them.
//!
//! Two rules are asserted here, each over a SET of configurations rather than over one:
//!
//! * A write stores a listener's client certificate handling as the request configured it —
//!   every member `MutualAuthenticationAttributes` declares, not only the mode — so the
//!   write echoes each of them and a later read reports them all back, with the settings the
//!   request left out carried at the value the service carries them at.
//! * A load balancer holds one listener per port, so a create on a port one of its listeners
//!   already holds is the modelled `DuplicateListenerException` ("A listener with the
//!   specified port already exists") whatever client certificate handling it asks for, and
//!   the listener keeps the configuration the first create stored.
//! * A CLIENT CERTIFICATE IDENTITY FILTER is stored only where the configuration carrying it
//!   could admit a connection by it — on a listener of the family the member is bracketed to
//!   ("[Network Load Balancers] The client certificate identity filters"), under the one mode
//!   that judges the client's own certificate ("You can specify filters only when the mode is
//!   `verify`"), and with a value of the form its field admits — and every other request
//!   stating one is refused and leaves the listener as it was.
//!
//! The rows differ along what those rules generalise over: which member of the
//! configuration is set or differs, and whether that member is a string, a boolean, an
//! enumerated value or a list — and, for the list, in its length, its order and the members
//! of one entry.
//!
//! `MutualAuthenticationAttributes$TrustStoreAssociationStatus` is the one member no row
//! drives: it "[i]ndicates a shared trust stores association status", which the service
//! reports rather than a caller configures.

use crate::forward_action_config_and_mutual_authentication::describe_listener;
use crate::alb_lambda_target_published_address::element;
use crate::listener_rules::{create_load_balancer, Form};
use crate::provisioning_loop::{
    action, call, create_http_target_group, emulator, first_text, members, p, seed_trust_store,
    Reply, TrustStoreSeed,
};
use crate::target_group_attributes_and_modification::create_target_group;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code of `DuplicateListenerException`, which `CreateListener` models
/// (`smithy_query(query="operation",operation="CreateListener")`: `awsQueryError` code
/// `DuplicateListener`).
const DUPLICATE_LISTENER: &str = "DuplicateListener";

/// The client certificate handling method a listener nothing configured a mode on is under:
/// `MutualAuthenticationAttributes$Mode` is "[t]he client certificate handling method. The
/// default value is `off`."
const DEFAULT_MODE: &str = "off";

/// A certificate ARN a TLS listener's default certificate resolves to, so a row reaches the
/// mutual authentication assertions rather than the certificate refusal pinned in
/// `all/listener_tls_certificates.rs`.
const CERTIFICATE: &str = "arn:aws:acm:us-west-2:000000000000:certificate/mtls-settings";

/// The client certificate handling method that judges the client's own certificate, which
/// `MutualAuthenticationAttributes$ClientCertificateIdentityFilters` is the one mode a filter
/// may be stated under: "You can specify filters only when the mode is `verify`."
const VERIFY_MODE: &str = "verify";

/// The awsQuery error code this service refuses a request its input rules reject with, which
/// is the class AWS answers a configuration clause stated in a member's own documentation in.
const VALIDATION_ERROR: &str = "ValidationError";

/// The protocol the rows create a Network Load Balancer's listener on, inside the bracket the
/// mutual authentication member carries ("[HTTPS and TLS listeners]").
const NETWORK_PROTOCOL: &str = "TLS";

/// The protocol an Application Load Balancer's listener is created on, the other value of that
/// same bracket.
const APPLICATION_PROTOCOL: &str = "HTTPS";

/// One client certificate identity filter, by the four members
/// `ClientCertificateIdentityFilter` declares and requires
/// (`smithy_query(query="shape",shape="ClientCertificateIdentityFilter")`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Filter {
    /// `Field`: "The possible values are: subject-cn … subject-ou … san-dns … san-uri".
    field: &'static str,
    /// `Action`: "The only supported action is `accept`" — so no row differs in it.
    action: &'static str,
    /// `MatchType`: "The possible values are `exact` and `prefix`".
    match_type: &'static str,
    /// `Value`: "The value to match."
    value: &'static str,
}

/// The filters the rows below are built from, each naming a different `Field` and
/// `MatchType` so a table spans the documented values rather than one of them.
const SUBJECT_CN: Filter = Filter {
    field: "subject-cn",
    action: "accept",
    match_type: "exact",
    value: "client.example.com",
};
const SAN_DNS: Filter = Filter {
    field: "san-dns",
    action: "accept",
    match_type: "prefix",
    value: "edge.",
};
const SAN_URI: Filter = Filter {
    field: "san-uri",
    action: "accept",
    // The example the member's own documentation gives for this field.
    match_type: "exact",
    value: "spiffe://example.com/workload",
};
const SUBJECT_OU: Filter = Filter {
    field: "subject-ou",
    action: "accept",
    match_type: "prefix",
    value: "payments",
};

/// One mutual authentication configuration a request carries: each member it names, and the
/// filters it configures. A member left `None` is a member the request does not carry at
/// all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Configuration {
    mode: Option<&'static str>,
    /// Which of the suite's trust stores the configuration names, by index.
    trust_store: Option<usize>,
    ignore_client_certificate_expiry: Option<bool>,
    advertise_trust_store_ca_names: Option<&'static str>,
    filters: Vec<Filter>,
}

impl Configuration {
    /// The request fields this configuration travels as, under the member's own prefix.
    fn fields(&self, trust_stores: &[String]) -> Form {
        let mut form = Form::new();
        if let Some(mode) = self.mode {
            form.push(p("MutualAuthentication.Mode", mode));
        }
        if let Some(index) = self.trust_store {
            form.push(p("MutualAuthentication.TrustStoreArn", &trust_stores[index]));
        }
        if let Some(ignored) = self.ignore_client_certificate_expiry {
            form.push(p(
                "MutualAuthentication.IgnoreClientCertificateExpiry",
                if ignored { "true" } else { "false" },
            ));
        }
        if let Some(advertised) = self.advertise_trust_store_ca_names {
            form.push(p(
                "MutualAuthentication.AdvertiseTrustStoreCaNames",
                advertised,
            ));
        }
        for (index, filter) in self.filters.iter().enumerate() {
            let at = format!(
                "MutualAuthentication.ClientCertificateIdentityFilters.member.{}",
                index + 1
            );
            form.push(p(&format!("{at}.Field"), filter.field));
            form.push(p(&format!("{at}.Action"), filter.action));
            form.push(p(&format!("{at}.MatchType"), filter.match_type));
            form.push(p(&format!("{at}.Value"), filter.value));
        }
        form
    }
}

/// What one reply reports of a listener's client certificate handling: the block's presence
/// and each member of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Reported {
    present: bool,
    mode: Option<String>,
    trust_store_arn: Option<String>,
    ignore_client_certificate_expiry: Option<String>,
    advertise_trust_store_ca_names: Option<String>,
    filters: Vec<(String, String, String, String)>,
}

impl Reported {
    /// This block as one line, for the assertion message that names what was reported:
    /// every member of it, in the order the model declares them.
    fn line(&self) -> String {
        format!(
            "present={} Mode={:?} TrustStoreArn={:?} IgnoreClientCertificateExpiry={:?} \
             AdvertiseTrustStoreCaNames={:?} ClientCertificateIdentityFilters={:?}",
            self.present,
            self.mode,
            self.trust_store_arn,
            self.ignore_client_certificate_expiry,
            self.advertise_trust_store_ca_names,
            self.filters,
        )
    }
}

/// The mutual authentication the one listener of `body` is reported under.
fn reported(body: &str) -> Reported {
    let listeners = members(body, "Listeners");
    let listener = listeners.first().cloned().unwrap_or_default();
    if !listener.contains("<MutualAuthentication>") {
        return Reported::default();
    }
    let block = element(&listener, "MutualAuthentication");
    Reported {
        present: true,
        mode: first_text(&block, "Mode"),
        trust_store_arn: first_text(&block, "TrustStoreArn"),
        ignore_client_certificate_expiry: first_text(&block, "IgnoreClientCertificateExpiry"),
        advertise_trust_store_ca_names: first_text(&block, "AdvertiseTrustStoreCaNames"),
        filters: members(&block, "ClientCertificateIdentityFilters")
            .iter()
            .map(|filter| {
                (
                    first_text(filter, "Field").unwrap_or_default(),
                    first_text(filter, "Action").unwrap_or_default(),
                    first_text(filter, "MatchType").unwrap_or_default(),
                    first_text(filter, "Value").unwrap_or_default(),
                )
            })
            .collect(),
    }
}

/// What a configuration must be reported as: every member it carried, with the mode filled
/// in at the documented default when the request named none — which is what a listener the
/// member is bracketed to is EFFECTIVELY under.
fn expected(configuration: &Configuration, trust_stores: &[String], effective: bool) -> Reported {
    Reported {
        present: true,
        mode: configuration
            .mode
            .map(str::to_string)
            .or_else(|| effective.then(|| DEFAULT_MODE.to_string())),
        trust_store_arn: configuration.trust_store.map(|index| trust_stores[index].clone()),
        ignore_client_certificate_expiry: configuration
            .ignore_client_certificate_expiry
            .map(|ignored| ignored.to_string()),
        advertise_trust_store_ca_names: configuration
            .advertise_trust_store_ca_names
            .map(str::to_string),
        filters: configuration
            .filters
            .iter()
            .map(|filter| {
                (
                    filter.field.to_string(),
                    filter.action.to_string(),
                    filter.match_type.to_string(),
                    filter.value.to_string(),
                )
            })
            .collect(),
    }
}

/// A network load balancer across two subnets — the family whose TLS listener the model
/// brackets the client certificate identity filters to ("[Network Load Balancers] The client
/// certificate identity filters").
async fn network_load_balancer(router: &MultiServiceRouter, name: &str) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", "network"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case create the network load balancer {name}: expected 200, got {} {}",
        reply.status, reply.body
    );
    reply.text("LoadBalancerArn").unwrap_or_else(|| {
        panic!(
            "case create the network load balancer {name}: no ARN in {}",
            reply.body
        )
    })
}

/// A `CreateListener` request for a TLS listener of `load_balancer` on `port`, forwarding to
/// `target_group`, carrying `configuration`.
fn create_listener_form(
    load_balancer: &str,
    target_group: &str,
    port: i32,
    configuration: &Configuration,
    trust_stores: &[String],
) -> Form {
    create_listener_form_on(
        load_balancer,
        NETWORK_PROTOCOL,
        target_group,
        port,
        configuration,
        trust_stores,
    )
}

/// The same request on `protocol`, which is what a row about the FAMILY the filters are
/// bracketed to varies: an Application Load Balancer's listener is created on the other
/// protocol of the mutual authentication bracket.
fn create_listener_form_on(
    load_balancer: &str,
    protocol: &str,
    target_group: &str,
    port: i32,
    configuration: &Configuration,
    trust_stores: &[String],
) -> Form {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer));
    form.push(p("Protocol", protocol));
    form.push(p("Port", &port.to_string()));
    form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", target_group));
    form.extend(configuration.fields(trust_stores));
    form
}

/// The two trust stores the configurations name, seeded so a configuration names a trust
/// store this account really holds.
fn trust_stores(engine: &std::sync::Arc<engine::InMemoryEngine>) -> Vec<String> {
    ["mtls-settings-one", "mtls-settings-two"]
        .iter()
        .enumerate()
        .map(|(index, name)| {
            seed_trust_store(
                engine,
                index,
                &TrustStoreSeed {
                    name,
                    certificates: 3,
                    revoked: 0,
                    settled: true,
                    tags: &[],
                },
            )
        })
        .collect()
}

/// A write stores every member of the configuration the request carried, and a read reports
/// them all back — the members the refreshed model declares beside the mode included.
#[tokio::test]
async fn every_mutual_authentication_setting_round_trips() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = create_target_group(
        &router,
        "mtls-settings-tg",
        &[("Protocol", "TCP"), ("Port", "443"), ("VpcId", "vpc-1")],
    )
    .await;
    let lb = network_load_balancer(&router, "mtls-settings-lb").await;

    // The rows differ in which members the configuration names and in how many filters it
    // carries: the mode alone, the whole configuration with one filter, the whole
    // configuration with several, and filters with no mode at all.
    let rows: Vec<(&str, Configuration)> = vec![
        (
            "the mode alone",
            Configuration {
                mode: Some("verify"),
                ..Configuration::default()
            },
        ),
        (
            "every member, with one filter",
            Configuration {
                mode: Some("verify"),
                trust_store: Some(0),
                ignore_client_certificate_expiry: Some(true),
                advertise_trust_store_ca_names: Some("on"),
                filters: vec![SUBJECT_CN],
            },
        ),
        (
            "every member, with three filters",
            Configuration {
                mode: Some("verify"),
                trust_store: Some(1),
                ignore_client_certificate_expiry: Some(false),
                advertise_trust_store_ca_names: Some("off"),
                filters: vec![SAN_DNS, SAN_URI, SUBJECT_OU],
            },
        ),
        (
            "filters naming no trust store of their own",
            Configuration {
                mode: Some(VERIFY_MODE),
                filters: vec![SUBJECT_OU],
                ..Configuration::default()
            },
        ),
    ];

    for (index, (case, configuration)) in rows.iter().enumerate() {
        let port = 9_000 + index as i32;
        let form = create_listener_form(&lb, &target_group, port, configuration, &stores);
        let created = call(&router, &form).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200 from CreateListener, got {} {}",
            created.status, created.body
        );
        // A WRITE echoes the configuration the request carried.
        let echoed = reported(&created.body);
        assert_eq!(
            echoed,
            expected(configuration, &stores, false),
            "case {case}: CreateListener must echo the configuration it was given, got {}",
            echoed.line()
        );

        // And a READ reports the configuration the listener is effectively under, which
        // fills the mode in and leaves every other member as it was configured.
        let listener = first_text(&created.body, "ListenerArn")
            .unwrap_or_else(|| panic!("case {case}: no ListenerArn in {}", created.body));
        let read = describe_listener(&router, &listener).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200 from DescribeListeners, got {} {}",
            read.status, read.body
        );
        let stored = reported(&read.body);
        assert_eq!(
            stored,
            expected(configuration, &stores, true),
            "case {case}: DescribeListeners must report the stored configuration, got {}",
            stored.line()
        );
    }
}

/// One row of the repeat table: how the repeat's configuration differs from the one the
/// listener was created with.
struct RepeatRow {
    case: &'static str,
    configuration: Configuration,
}

/// A load balancer holds one listener per port, so a create on the port a listener already
/// holds is the modelled duplicate WHATEVER client certificate handling it asks for — the
/// configuration the listener was created with as much as any other — and the listener keeps
/// the configuration the first create stored.
#[tokio::test]
async fn a_create_repeat_on_a_held_port_is_refused_whatever_its_mutual_authentication() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = create_target_group(
        &router,
        "mtls-repeat-tg",
        &[("Protocol", "TCP"), ("Port", "443"), ("VpcId", "vpc-1")],
    )
    .await;
    let lb = network_load_balancer(&router, "mtls-repeat-lb").await;

    /// The configuration the listener under test is created with, which every row below
    /// repeats.
    fn base() -> Configuration {
        Configuration {
            mode: Some("verify"),
            trust_store: Some(0),
            ignore_client_certificate_expiry: Some(true),
            advertise_trust_store_ca_names: Some("on"),
            filters: vec![SUBJECT_CN, SAN_DNS],
        }
    }

    let port = 443;
    let created = call(
        &router,
        &create_listener_form(&lb, &target_group, port, &base(), &stores),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case the first create: expected 200, got {} {}",
        created.status, created.body
    );
    let listener = first_text(&created.body, "ListenerArn")
        .unwrap_or_else(|| panic!("case the first create: no ListenerArn in {}", created.body));

    let rows: Vec<RepeatRow> = vec![
        RepeatRow {
            case: "the same configuration",
            configuration: base(),
        },
        RepeatRow {
            case: "the same filters in the other order, which admit the same connections",
            configuration: Configuration {
                filters: vec![SAN_DNS, SUBJECT_CN],
                ..base()
            },
        },
        RepeatRow {
            // The mode the filters cannot be stated under, and so a repeat that states
            // none: a filter outside the `verify` mode is refused by its own rule, which
            // `a_filter_is_stated_only_under_the_mode_that_judges_a_certificate` pins.
            case: "a different mode, and the configuration that mode admits",
            configuration: Configuration {
                mode: Some(DEFAULT_MODE),
                filters: Vec::new(),
                ..base()
            },
        },
        RepeatRow {
            case: "a different trust store",
            configuration: Configuration {
                trust_store: Some(1),
                ..base()
            },
        },
        RepeatRow {
            case: "a different expired-certificate handling",
            configuration: Configuration {
                ignore_client_certificate_expiry: Some(false),
                ..base()
            },
        },
        RepeatRow {
            case: "no expired-certificate handling at all",
            configuration: Configuration {
                ignore_client_certificate_expiry: None,
                ..base()
            },
        },
        RepeatRow {
            case: "a different CA name advertisement",
            configuration: Configuration {
                advertise_trust_store_ca_names: Some("off"),
                ..base()
            },
        },
        RepeatRow {
            case: "one filter's field",
            configuration: Configuration {
                filters: vec![
                    Filter {
                        field: "subject-ou",
                        ..SUBJECT_CN
                    },
                    SAN_DNS,
                ],
                ..base()
            },
        },
        RepeatRow {
            case: "one filter's match type",
            configuration: Configuration {
                filters: vec![
                    Filter {
                        match_type: "prefix",
                        ..SUBJECT_CN
                    },
                    SAN_DNS,
                ],
                ..base()
            },
        },
        RepeatRow {
            case: "one filter's value",
            configuration: Configuration {
                filters: vec![
                    Filter {
                        value: "other.example.com",
                        ..SUBJECT_CN
                    },
                    SAN_DNS,
                ],
                ..base()
            },
        },
        RepeatRow {
            case: "one filter fewer",
            configuration: Configuration {
                filters: vec![SUBJECT_CN],
                ..base()
            },
        },
        RepeatRow {
            case: "one filter more",
            configuration: Configuration {
                filters: vec![SUBJECT_CN, SAN_DNS, SAN_URI],
                ..base()
            },
        },
        RepeatRow {
            case: "no client certificate handling at all",
            configuration: Configuration::default(),
        },
    ];

    for row in &rows {
        let repeat = call(
            &router,
            &create_listener_form(&lb, &target_group, port, &row.configuration, &stores),
        )
        .await;
        assert_eq!(
            (repeat.status, repeat.error_code().as_str()),
            (400, DUPLICATE_LISTENER),
            "case {}: expected 400 {DUPLICATE_LISTENER}, got {} {}",
            row.case,
            repeat.status,
            repeat.body
        );
        // However it was answered, the repeat left the listener under the configuration the
        // first create stored.
        let read = describe_listener(&router, &listener).await;
        let stored = reported(&read.body);
        assert_eq!(
            stored,
            expected(&base(), &stores, true),
            "case {}: the repeat must have changed nothing, got {}",
            row.case,
            stored.line()
        );
    }
}

/// A listener MOVED between the two protocols the member is bracketed to keeps its client
/// certificate handling, and one moved outside that bracket loses it — the bracket being
/// "[HTTPS and TLS listeners]" on both writes that set the member.
#[tokio::test]
async fn a_listener_keeps_its_client_certificate_handling_across_the_bracket() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = create_target_group(
        &router,
        "mtls-move-tg",
        &[("Protocol", "TCP"), ("Port", "443"), ("VpcId", "vpc-1")],
    )
    .await;
    let lb = network_load_balancer(&router, "mtls-move-lb").await;

    let configuration = Configuration {
        mode: Some("verify"),
        trust_store: Some(0),
        ignore_client_certificate_expiry: Some(true),
        advertise_trust_store_ca_names: Some("on"),
        filters: vec![SAN_URI],
    };
    let created = call(
        &router,
        &create_listener_form(&lb, &target_group, 8_443, &configuration, &stores),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case the TLS listener: expected 200, got {} {}",
        created.status, created.body
    );
    let listener = first_text(&created.body, "ListenerArn")
        .unwrap_or_else(|| panic!("case the TLS listener: no ListenerArn in {}", created.body));

    // TLS to HTTPS: both are inside the bracket, so the configuration survives the move
    // whole.
    let moved = modify_protocol(&router, &listener, "HTTPS", true).await;
    assert_eq!(
        moved.status, 200,
        "case moved onto HTTPS: expected 200 from ModifyListener, got {} {}",
        moved.status, moved.body
    );
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        expected(&configuration, &stores, true),
        "case moved onto HTTPS: the listener must keep its configuration, got {}",
        stored.line()
    );

    // And outside the bracket there is no client certificate handling to report at all.
    let moved = modify_protocol(&router, &listener, "TCP", false).await;
    assert_eq!(
        moved.status, 200,
        "case moved onto TCP: expected 200 from ModifyListener, got {} {}",
        moved.status, moved.body
    );
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        Reported::default(),
        "case moved onto TCP: expected no mutual authentication, got {}",
        stored.line()
    );
}

/// Move `listener` onto `protocol`, naming a default certificate when the protocol it is
/// left on carries one.
async fn modify_protocol(
    router: &MultiServiceRouter,
    listener: &str,
    protocol: &str,
    certificate: bool,
) -> Reply {
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", listener));
    form.push(p("Protocol", protocol));
    if certificate {
        form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    }
    call(router, &form).await
}

/// The target group a Network Load Balancer's listener forwards to, created for `name`.
async fn network_target_group(router: &MultiServiceRouter, name: &str) -> String {
    create_target_group(
        router,
        name,
        &[("Protocol", "TCP"), ("Port", "443"), ("VpcId", "vpc-1")],
    )
    .await
}

/// The PORTS the listeners of `load_balancer` hold, which is how a refused create is shown to
/// have minted no listener at all rather than one carrying a configuration nobody asked for.
async fn listener_ports(router: &MultiServiceRouter, load_balancer: &str) -> Vec<String> {
    let mut form = action("DescribeListeners");
    form.push(p("LoadBalancerArn", load_balancer));
    let reply = call(router, &form).await;
    members(&reply.body, "Listeners")
        .iter()
        .filter_map(|listener| first_text(listener, "Port"))
        .collect()
}

/// A `ModifyListener` request carrying `configuration` and nothing else, so the call is judged
/// on the client certificate handling it would leave behind.
fn modify_listener_form(
    listener: &str,
    configuration: &Configuration,
    trust_stores: &[String],
) -> Form {
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", listener));
    form.extend(configuration.fields(trust_stores));
    form
}

/// What a refusal must be: the input class this service refuses a configuration clause stated
/// in a member's own documentation with, and a message naming what the caller has to fix.
fn assert_refused(case: &str, reply: &Reply, names: &str) {
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case {case}: expected 400 {VALIDATION_ERROR}, got {} {}",
        reply.status,
        reply.body
    );
    let message = first_text(&reply.body, "Message").unwrap_or_default();
    assert!(
        message.contains(names),
        "case {case}: the refusal must name {names:?}, got {message}"
    );
}

/// A filter admits a connection only where the mode judges the client's own certificate, so a
/// configuration stating one under any other mode is REFUSED and mints nothing — while a
/// configuration stating no filter is served whatever its mode, which is the documented form
/// of a listener that admits every certificate its trust store vouches for.
#[tokio::test]
async fn a_filter_is_stated_only_under_the_mode_that_judges_a_certificate() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = network_target_group(&router, "mtls-mode-tg").await;
    let lb = network_load_balancer(&router, "mtls-mode-lb").await;

    // The rows differ in the mode the configuration states — each documented value, and no
    // mode at all — crossed with whether it states a filter, and in how many filters and of
    // which fields it states.
    let rows: Vec<(&str, Configuration, bool)> = vec![
        (
            "the verifying mode with one filter",
            Configuration {
                mode: Some(VERIFY_MODE),
                trust_store: Some(0),
                filters: vec![SUBJECT_CN],
                ..Configuration::default()
            },
            true,
        ),
        (
            "the verifying mode with one filter of every documented field",
            Configuration {
                mode: Some(VERIFY_MODE),
                trust_store: Some(1),
                filters: vec![SUBJECT_CN, SUBJECT_OU, SAN_DNS, SAN_URI],
                ..Configuration::default()
            },
            true,
        ),
        (
            "the default mode with one filter",
            Configuration {
                mode: Some(DEFAULT_MODE),
                trust_store: Some(0),
                filters: vec![SUBJECT_CN],
                ..Configuration::default()
            },
            false,
        ),
        (
            "the passthrough mode with one filter",
            Configuration {
                mode: Some("passthrough"),
                filters: vec![SAN_DNS],
                ..Configuration::default()
            },
            false,
        ),
        (
            "no mode at all with one filter",
            Configuration {
                trust_store: Some(0),
                filters: vec![SUBJECT_OU],
                ..Configuration::default()
            },
            false,
        ),
        (
            "the default mode with no filter",
            Configuration {
                mode: Some(DEFAULT_MODE),
                ..Configuration::default()
            },
            true,
        ),
        (
            "no mode at all and no filter",
            Configuration::default(),
            true,
        ),
    ];

    for (index, (case, configuration, served)) in rows.iter().enumerate() {
        let port = 9_100 + index as i32;
        let form = create_listener_form(&lb, &target_group, port, configuration, &stores);
        let reply = call(&router, &form).await;
        if !served {
            assert_refused(case, &reply, "ClientCertificateIdentityFilters");
            let held = listener_ports(&router, &lb).await;
            assert!(
                !held.contains(&port.to_string()),
                "case {case}: the refused create must have minted no listener, got ports {held:?}"
            );
            continue;
        }
        assert_eq!(
            reply.status, 200,
            "case {case}: expected 200 from CreateListener, got {} {}",
            reply.status, reply.body
        );
        let listener = first_text(&reply.body, "ListenerArn")
            .unwrap_or_else(|| panic!("case {case}: no ListenerArn in {}", reply.body));
        let read = describe_listener(&router, &listener).await;
        let stored = reported(&read.body);
        assert_eq!(
            stored,
            expected(configuration, &stores, true),
            "case {case}: the listener must report the configuration it was given, got {}",
            stored.line()
        );
    }
}

/// The filters are bracketed to ONE family of load balancer, so a request stating one for any
/// other family is refused and mints nothing, while the same request carrying no filter is
/// served — and the same filter is stored on a listener of the family the member names.
#[tokio::test]
async fn a_filter_is_stated_only_for_the_family_the_member_is_bracketed_to() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let application = create_load_balancer(&router, "mtls-family-alb").await;
    let http_group = create_http_target_group(&router, "mtls-family-tg").await;
    let configuration = Configuration {
        mode: Some(VERIFY_MODE),
        trust_store: Some(0),
        filters: vec![SUBJECT_CN],
        ..Configuration::default()
    };

    let refused = call(
        &router,
        &create_listener_form_on(
            &application,
            APPLICATION_PROTOCOL,
            &http_group,
            443,
            &configuration,
            &stores,
        ),
    )
    .await;
    assert_refused(
        "a filter on an application listener",
        &refused,
        "client certificate identity filter",
    );
    let held = listener_ports(&router, &application).await;
    assert!(
        held.is_empty(),
        "case a filter on an application listener: the refused create must have minted no \
         listener, got ports {held:?}"
    );

    // The same configuration carrying no filter is the valid form of that request: the mode
    // and the trust store belong to every family whose listener handles client certificates.
    let without = Configuration {
        filters: Vec::new(),
        ..configuration.clone()
    };
    let served = call(
        &router,
        &create_listener_form_on(
            &application,
            APPLICATION_PROTOCOL,
            &http_group,
            443,
            &without,
            &stores,
        ),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case an application listener stating no filter: expected 200, got {} {}",
        served.status, served.body
    );

    // And on the family the member is bracketed to the very same filter is stored.
    let network = network_load_balancer(&router, "mtls-family-nlb").await;
    let target_group = network_target_group(&router, "mtls-family-tcp-tg").await;
    let created = call(
        &router,
        &create_listener_form(&network, &target_group, 443, &configuration, &stores),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case a filter on a network listener: expected 200, got {} {}",
        created.status, created.body
    );
    let listener = first_text(&created.body, "ListenerArn").unwrap_or_else(|| {
        panic!(
            "case a filter on a network listener: no ListenerArn in {}",
            created.body
        )
    });
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        expected(&configuration, &stores, true),
        "case a filter on a network listener: the listener must report its filters, got {}",
        stored.line()
    );
}

/// One row of the value table: the field and match type the value is stated under, the value
/// itself, and whether the create is served.
struct ValueRow {
    case: &'static str,
    field: &'static str,
    match_type: &'static str,
    value: String,
    served: bool,
}

/// The published length bound of `ClientCertificateIdentityFilter$Value` — "[t]he value must
/// be 1–256 printable ASCII characters", which the model states as `length 1..256`
/// (`smithy_query(query="shape",shape="ClientCertificateIdentityFilter")`).
const LONGEST_VALUE: usize = 256;

/// A `CreateListener` request whose one filter is `row`, under the mode a filter is stated.
fn value_row_form(
    load_balancer: &str,
    target_group: &str,
    port: i32,
    trust_store: &str,
    row: &ValueRow,
) -> Form {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer));
    form.push(p("Protocol", NETWORK_PROTOCOL));
    form.push(p("Port", &port.to_string()));
    form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", target_group));
    form.push(p("MutualAuthentication.Mode", VERIFY_MODE));
    form.push(p("MutualAuthentication.TrustStoreArn", trust_store));
    let at = "MutualAuthentication.ClientCertificateIdentityFilters.member.1";
    form.push(p(&format!("{at}.Field"), row.field));
    form.push(p(&format!("{at}.Action"), "accept"));
    form.push(p(&format!("{at}.MatchType"), row.match_type));
    form.push(p(&format!("{at}.Value"), &row.value));
    form
}

/// A filter's VALUE holds the form the field it matches admits — printable ASCII for every
/// field, a scheme-shaped beginning for the URI field, a colon when such a match is exact, and
/// a length inside the model's own bound — and a value outside that form is refused.
#[tokio::test]
async fn a_filter_value_holds_the_form_its_field_admits() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = network_target_group(&router, "mtls-value-tg").await;
    let lb = network_load_balancer(&router, "mtls-value-lb").await;

    // The rows span what the value rules generalise over: each documented field, both match
    // types, the characters each clause turns on, and both sides of the published length
    // bound.
    let rows: Vec<ValueRow> = vec![
        ValueRow {
            case: "a subject common name",
            field: "subject-cn",
            match_type: "exact",
            value: "client.example.com".to_string(),
            served: true,
        },
        ValueRow {
            case: "an organizational unit holding a space",
            field: "subject-ou",
            match_type: "prefix",
            value: "payments team".to_string(),
            served: true,
        },
        ValueRow {
            case: "a DNS name prefix",
            field: "san-dns",
            match_type: "prefix",
            value: "edge.".to_string(),
            served: true,
        },
        ValueRow {
            case: "a value outside ASCII",
            field: "subject-cn",
            match_type: "exact",
            value: "clientÉ.example.com".to_string(),
            served: false,
        },
        ValueRow {
            case: "a whole URI",
            field: "san-uri",
            match_type: "exact",
            value: "spiffe://example.com/workload".to_string(),
            served: true,
        },
        ValueRow {
            case: "a scheme prefix carrying no colon",
            field: "san-uri",
            match_type: "prefix",
            value: "spiffe".to_string(),
            served: true,
        },
        ValueRow {
            case: "a scheme prefix carrying the punctuation a scheme admits",
            field: "san-uri",
            match_type: "prefix",
            value: "sp+if-fe.1".to_string(),
            served: true,
        },
        ValueRow {
            case: "an exact URI match carrying no colon",
            field: "san-uri",
            match_type: "exact",
            value: "spiffe".to_string(),
            served: false,
        },
        ValueRow {
            case: "a URI beginning with a digit",
            field: "san-uri",
            match_type: "exact",
            value: "1spiffe://example.com".to_string(),
            served: false,
        },
        ValueRow {
            case: "a URI whose scheme holds an underscore",
            field: "san-uri",
            match_type: "exact",
            value: "sp_iffe://example.com".to_string(),
            served: false,
        },
        ValueRow {
            case: "a value at the published length bound",
            field: "subject-cn",
            match_type: "prefix",
            value: "a".repeat(LONGEST_VALUE),
            served: true,
        },
        ValueRow {
            case: "a value one character past that bound",
            field: "subject-cn",
            match_type: "prefix",
            value: "a".repeat(LONGEST_VALUE + 1),
            served: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let port = 9_200 + index as i32;
        let form = value_row_form(&lb, &target_group, port, &stores[0], row);
        let reply = call(&router, &form).await;
        if !row.served {
            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (400, VALIDATION_ERROR),
                "case {}: expected 400 {VALIDATION_ERROR}, got {} {}",
                row.case,
                reply.status,
                reply.body
            );
            let held = listener_ports(&router, &lb).await;
            assert!(
                !held.contains(&port.to_string()),
                "case {}: the refused create must have minted no listener, got ports {held:?}",
                row.case
            );
            continue;
        }
        assert_eq!(
            reply.status, 200,
            "case {}: expected 200 from CreateListener, got {} {}",
            row.case, reply.status, reply.body
        );
        let listener = first_text(&reply.body, "ListenerArn")
            .unwrap_or_else(|| panic!("case {}: no ListenerArn in {}", row.case, reply.body));
        let read = describe_listener(&router, &listener).await;
        let stored = reported(&read.body);
        assert_eq!(
            stored.filters,
            vec![(
                row.field.to_string(),
                "accept".to_string(),
                row.match_type.to_string(),
                row.value.clone(),
            )],
            "case {}: the listener must report the filter it was given, got {}",
            row.case,
            stored.line()
        );
    }
}

/// A MODIFICATION is judged by the same rules the create reads the filters by, against the
/// configuration it would LEAVE behind: a call stating a filter under another mode, or on a
/// listener of a family the member is not bracketed to, is refused and the listener keeps the
/// filters it had.
#[tokio::test]
async fn a_modification_judges_the_filters_it_would_leave_behind() {
    let (router, engine) = emulator();
    let stores = trust_stores(&engine);
    let target_group = network_target_group(&router, "mtls-modify-tg").await;
    let lb = network_load_balancer(&router, "mtls-modify-lb").await;

    let created_with = Configuration {
        mode: Some(VERIFY_MODE),
        trust_store: Some(0),
        filters: vec![SUBJECT_CN],
        ..Configuration::default()
    };
    let created = call(
        &router,
        &create_listener_form(&lb, &target_group, 443, &created_with, &stores),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case the first create: expected 200, got {} {}",
        created.status, created.body
    );
    let listener = first_text(&created.body, "ListenerArn")
        .unwrap_or_else(|| panic!("case the first create: no ListenerArn in {}", created.body));

    // A modification that would leave the filters under a mode that judges no certificate is
    // refused, and the listener keeps the configuration it had.
    let refused = call(
        &router,
        &modify_listener_form(
            &listener,
            &Configuration {
                mode: Some(DEFAULT_MODE),
                ..created_with.clone()
            },
            &stores,
        ),
    )
    .await;
    assert_refused(
        "a modification leaving the filters under the default mode",
        &refused,
        "ClientCertificateIdentityFilters",
    );
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        expected(&created_with, &stores, true),
        "case a modification leaving the filters under the default mode: the refused call must \
         have changed nothing, got {}",
        stored.line()
    );

    // One that replaces them under the mode that uses them is served, and the listener reports
    // the filters it was left with.
    let replaced_with = Configuration {
        mode: Some(VERIFY_MODE),
        trust_store: Some(1),
        filters: vec![SAN_DNS, SUBJECT_OU],
        ..Configuration::default()
    };
    let replaced = call(
        &router,
        &modify_listener_form(&listener, &replaced_with, &stores),
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case replacing the filters: expected 200 from ModifyListener, got {} {}",
        replaced.status, replaced.body
    );
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        expected(&replaced_with, &stores, true),
        "case replacing the filters: the listener must report the filters it was left with, \
         got {}",
        stored.line()
    );

    // And one that drops them, leaving the mode that admits none, is served too.
    let dropped_to = Configuration {
        mode: Some(DEFAULT_MODE),
        ..Configuration::default()
    };
    let dropped = call(
        &router,
        &modify_listener_form(&listener, &dropped_to, &stores),
    )
    .await;
    assert_eq!(
        dropped.status, 200,
        "case dropping the filters: expected 200 from ModifyListener, got {} {}",
        dropped.status, dropped.body
    );
    let read = describe_listener(&router, &listener).await;
    let stored = reported(&read.body);
    assert_eq!(
        stored,
        expected(&dropped_to, &stores, true),
        "case dropping the filters: the listener must report the configuration it was left \
         under, got {}",
        stored.line()
    );

    // The family bracket is read by the modification as well: an Application Load Balancer's
    // listener cannot be left carrying a filter.
    let application = create_load_balancer(&router, "mtls-modify-alb").await;
    let http_group = create_http_target_group(&router, "mtls-modify-http-tg").await;
    let on_application = call(
        &router,
        &create_listener_form_on(
            &application,
            APPLICATION_PROTOCOL,
            &http_group,
            443,
            &Configuration {
                mode: Some(VERIFY_MODE),
                ..Configuration::default()
            },
            &stores,
        ),
    )
    .await;
    assert_eq!(
        on_application.status, 200,
        "case the application listener: expected 200, got {} {}",
        on_application.status, on_application.body
    );
    let application_listener = first_text(&on_application.body, "ListenerArn").unwrap_or_else(|| {
        panic!(
            "case the application listener: no ListenerArn in {}",
            on_application.body
        )
    });
    let refused = call(
        &router,
        &modify_listener_form(&application_listener, &created_with, &stores),
    )
    .await;
    assert_refused(
        "a modification adding a filter to an application listener",
        &refused,
        "client certificate identity filter",
    );
    let read = describe_listener(&router, &application_listener).await;
    let stored = reported(&read.body);
    assert!(
        stored.filters.is_empty(),
        "case a modification adding a filter to an application listener: the refused call must \
         have changed nothing, got {}",
        stored.line()
    );
}
