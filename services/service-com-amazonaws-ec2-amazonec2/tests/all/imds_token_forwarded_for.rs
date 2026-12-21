// SPDX-License-Identifier: CC0-1.0

//! What the instance metadata service answers a SESSION TOKEN request that was FORWARDED to
//! it, driven over the wire the service actually speaks — `ec2Query`, through the crate's
//! shared [`super::ec2_query`] harness: a launch whose guest probes the service, and then that
//! instance's own CONSOLE (`GetConsoleOutput`), which is where the guest's verdict is
//! observable.
//!
//! RULE: a request for a session token that carries a forwarding header did not come from a
//! program ON the machine, so the metadata service refuses it — "in addition, the PUT request
//! is rejected if it contains an `X-Forwarded-For` header" (the Amazon EC2 User Guide's "Add
//! defense in depth against open firewalls, reverse proxies, and SSRF vulnerabilities") — while
//! the same request WITHOUT that header is served a token. That is what stops a reverse proxy
//! or a server-side request forgery in a workload from obtaining the machine's credentials, so
//! a client that hardens an instance verifies exactly this pair.
//!
//! The rows below span that class rather than one recorded probe: the header carries one
//! address, several addresses as a proxy chain appends them, and a name written in lower case,
//! and each is compared against the plain request made by the same guest in the same boot.

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, member};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The prefix each line the probe writes to the console carries, so the guest's verdict can be
/// told from everything else it wrote.
const MARKER: &str = "IMDS-PROBE";

/// The status the metadata service serves a token request it answers.
const SERVED: &str = "200";

/// The status it answers a token request that was forwarded to it.
const FORBIDDEN: &str = "403";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The metadata service's own address, read from the service rather than written here.
fn metadata() -> String {
    format!("http://{}", ec2::state::metadata_address())
}

/// One emulator over its own engine with one AMI of the calling account seeded, answered
/// beside its image id.
fn emulator() -> (MultiServiceRouter, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, image_id)
}

/// The `#cloud-config` user data whose every-boot program runs `commands`.
fn cloud_config(commands: &[String]) -> String {
    let mut written = String::from("#cloud-config\nbootcmd:\n");
    for command in commands {
        written.push_str("  - '");
        written.push_str(&command.replace('\'', "''"));
        written.push_str("'\n");
    }
    written
}

/// The command that asks the metadata service for a token with `headers` beside the lifetime
/// one and writes the STATUS it answered to the console under `label`.
fn probes(label: &str, headers: &[(&str, &str)]) -> String {
    let mut written = format!(
        "echo \"{MARKER} {label} $(curl -s -o /dev/null -w '%{{http_code}}' -X PUT \
         -H \"X-aws-ec2-metadata-token-ttl-seconds: 21600\""
    );
    for (name, value) in headers {
        written.push_str(&format!(" -H \"{name}: {value}\""));
    }
    written.push_str(&format!(" {}/latest/api/token)\" > /dev/console", metadata()));
    written
}

/// Launch one instance whose user data is `user_data`, answering its id.
async fn launch(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    user_data: &str,
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(user_data),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must be served, got {status}: {body}"
    );
    elements(&body, "instanceId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// One instance's console as text.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetConsoleOutput must be served, got {status}: {body}"
    );
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// What the guest wrote under `label`, as the console carries it.
fn answered(text: &str, label: &str) -> Option<String> {
    let prefix = format!("{MARKER} {label}");
    text.lines()
        .filter_map(|line| line.strip_prefix(prefix.as_str()))
        .map(|rest| rest.trim().to_string())
        .next_back()
}

/// Look again at the console until the guest has written the line `label` names, or a generous
/// deadline passes — the CONDITION is what is waited for, never a span of the clock.
async fn awaited(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    label: &str,
) -> String {
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 40;
    loop {
        let text = console(router, case, instance_id).await;
        if let Some(written) = answered(&text, label) {
            return written;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest's probe line {label:?} never reached the instance's \
             console output, which carried {text:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// One row of the table: the label the guest writes the status under, the headers the token
/// request carries beside the lifetime one, and the status the service answers it.
type Row = (&'static str, Vec<(&'static str, &'static str)>, &'static str);

/// RULE: the plain token request is served and the one carrying a forwarding header is
/// refused, as the guest itself reads it.
#[tokio::test]
async fn a_token_put_carrying_a_forwarding_header_is_refused_while_the_plain_put_is_served() {
    let case = "a guest probing the token path";
    let (router, image_id) = emulator();

    let rows: [Row; 5] = [
        ("plain-first", Vec::new(), SERVED),
        (
            "one-address",
            vec![("X-Forwarded-For", "203.0.113.9")],
            FORBIDDEN,
        ),
        (
            "proxy-chain",
            vec![("X-Forwarded-For", "203.0.113.9, 198.51.100.4")],
            FORBIDDEN,
        ),
        (
            "lower-case-header",
            vec![("x-forwarded-for", "192.0.2.7")],
            FORBIDDEN,
        ),
        ("plain-second", Vec::new(), SERVED),
    ];

    let commands: Vec<String> = rows
        .iter()
        .map(|(label, headers, _)| probes(label, headers))
        .collect();
    let instance_id = launch(&router, case, &image_id, &cloud_config(&commands)).await;

    for (label, headers, expected) in &rows {
        let written = awaited(&router, case, &instance_id, label).await;
        assert_eq!(
            written, *expected,
            "case {case:?}: the token request carrying {headers:?} must be answered {expected}, \
             the guest read {written:?}"
        );
    }
}
