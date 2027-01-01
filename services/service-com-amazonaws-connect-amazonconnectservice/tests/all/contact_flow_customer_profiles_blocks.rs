// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER PROFILES blocks of an Amazon Connect contact flow, observed where a client
//! observes them: as the branch the contact took, read back through `GetContactAttributes`,
//! and as the profiles Customer Profiles' OWN surface then holds.
//!
//! The RULE under test, in three halves, one table each. Starting a contact "[i]nitiates a
//! flow" (`StartTaskContact`), so each action of the flow's content executes against that
//! contact; a Customer Profiles action acts in the Customer Profiles domain the instance is
//! integrated with — the domain holding an integration whose `Uri` is the instance's own ARN
//! and whose name carries the prefix Amazon Connect requires — and hands the contact on down
//! its success transition or down the `Transitions.Errors` branch named for what the domain
//! answered. So:
//!
//! 1. **A create block writes a profile into that domain and takes its success branch, and
//!    takes its error branch whenever it cannot**: when the instance is integrated with no
//!    domain at all, when the domain it is integrated with is named outside the prefix Amazon
//!    Connect can use, and when the data the block carries is a value Customer Profiles itself
//!    refuses. A block that succeeded leaves exactly one profile in the domain, found by
//!    Customer Profiles' own `SearchProfiles`; a block that failed leaves none.
//! 2. **A lookup block routes on HOW MANY profiles it matched**: none takes the
//!    `NoneFoundError` branch, exactly one takes the success branch and publishes that
//!    profile for the rest of the flow to reference, and more than one takes the
//!    `MultipleFoundError` branch — a block that cannot say which profile the contact is
//!    has not found one.
//! 3. **An update block writes through to the profile, and leaves it exactly as it was when
//!    Customer Profiles refuses the value it carried**: the profile the domain holds
//!    afterwards is the one Customer Profiles reports, not what the flow asked for.
//!
//! Two services have to agree for any of it to hold — Amazon Connect runs the flow and takes
//! the branch, Customer Profiles holds the domain, the integration and the profiles — and
//! this crate, which owns the flow, mounts both on one engine here (Customer Profiles is one
//! of its dev-dependencies), exactly as `core/router/src/lib.rs` mounts them. It moved from
//! `core/router/tests/all/connect_contact_flow_customer_profiles_blocks.rs` row for row and
//! assertion for assertion, because that crate's one integration-test target links every
//! service crate of the workspace and its compiled code has to stay inside the link budget
//! the x86-64 release is measured against.
//!
//! The rows differ along what each rule generalises over: whether the instance is integrated at
//! all and under what domain name, whether the value the block carries is inside the length
//! Customer Profiles' own members admit or one past it, how many profiles a lookup matches
//! (none, one, several), and whether an update's value is accepted or refused.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region every resource it makes
/// belongs to.
const REGION: &str = "us-east-1";

/// Amazon Connect's signing name, which is what routes a request to it.
const CONNECT_SIGNING_NAME: &str = "connect";

/// Customer Profiles' signing name.
const PROFILES_SIGNING_NAME: &str = "profile";

/// The prefix a Customer Profiles domain's name must carry for an Amazon Connect instance to
/// use it — spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make this suite pass.
const CONNECT_DOMAIN_PREFIX: &str = "amazon-connect-";

/// The longest value Customer Profiles' own profile members admit
/// (`smithy_query(query="operation",operation="CreateProfile")` — every standard member is a
/// `sensitiveString1To255`), so a value of one more character is one that service refuses.
const MAX_PROFILE_VALUE: usize = 255;

/// How long a row keeps looking for the attributes a flow sets before giving up, and how long
/// between looks. Generous: what is waited on is the CONDITION — the flow having reached the
/// attribute action on the branch it took — and never a span.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The attribute the flows below record the branch they took under.
const BRANCH: &str = "branch";
/// The attribute the lookup flow records its outcome under.
const OUTCOME: &str = "outcome";

/// The emulator these rows run against: Amazon Connect and Customer Profiles on ONE engine —
/// the shape `core/router/src/lib.rs` mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope is what routes a request here.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_connect_amazonconnectservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_customerprofiles_customerprofiles_20200815::EmulatedService::new(
            engine,
        ),
    );
    Emulator { router }
}

/// One answered request: its status and its parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn ok(&self, case: &str, what: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: {what} must be served, got {} {}",
            self.status, self.body
        );
        &self.body
    }
}

impl Emulator {
    async fn send(
        &self,
        signing_name: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> Answer {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let payload = match body {
            Some(value) => serde_json::to_vec(&value).expect("the body serializes"),
            None => Vec::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    /// One Amazon Connect call.
    async fn connect(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        self.send(CONNECT_SIGNING_NAME, method, uri, body).await
    }

    /// One Customer Profiles call.
    async fn profiles(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        self.send(PROFILES_SIGNING_NAME, method, uri, body).await
    }

    /// An instance of Amazon Connect, as `(Id, Arn)`.
    async fn given_instance(&self, case: &str) -> (String, String) {
        let created = self
            .connect(
                "PUT",
                "/instance",
                Some(json!({
                    "IdentityManagementType": "CONNECT_MANAGED",
                    "InstanceAlias": "flowprofiles",
                    "InboundCallsEnabled": true,
                    "OutboundCallsEnabled": false,
                })),
            )
            .await;
        let body = created.ok(case, "CreateInstance").clone();
        (
            body["Id"].as_str().expect("an instance Id").to_string(),
            body["Arn"].as_str().expect("an instance Arn").to_string(),
        )
    }

    /// A Customer Profiles domain called `domain_name`, with `instance_arn` integrated into it.
    async fn given_domain(&self, case: &str, domain_name: &str, instance_arn: Option<&str>) {
        self.profiles(
            "POST",
            &format!("/domains/{domain_name}"),
            Some(json!({ "DefaultExpirationDays": 1 })),
        )
        .await
        .ok(case, "CreateDomain");
        if let Some(instance_arn) = instance_arn {
            self.profiles(
                "PUT",
                &format!("/domains/{domain_name}/integrations"),
                Some(json!({ "Uri": instance_arn, "ObjectTypeName": "CTR" })),
            )
            .await
            .ok(case, "PutIntegration");
        }
    }

    /// A published flow of `instance_id` from `content`, handed back as its `ContactFlowId`.
    async fn given_flow(&self, case: &str, instance_id: &str, content: &str) -> String {
        let created = self
            .connect(
                "PUT",
                &format!("/contact-flows/{instance_id}"),
                Some(json!({
                    "Name": "the flow under test",
                    "Type": "CONTACT_FLOW",
                    "Content": content,
                })),
            )
            .await;
        created
            .ok(case, "CreateContactFlow")["ContactFlowId"]
            .as_str()
            .expect("a ContactFlowId")
            .to_string()
    }

    /// `StartTaskContact` on `flow_id` with `attributes`, handed back as its `ContactId`.
    async fn started_contact(
        &self,
        case: &str,
        instance_id: &str,
        flow_id: &str,
        attributes: Value,
    ) -> String {
        let mut body = json!({
            "InstanceId": instance_id,
            "ContactFlowId": flow_id,
            "Name": "Call the customer back",
        });
        if !attributes.as_object().expect("a map").is_empty() {
            body["Attributes"] = attributes;
        }
        let started = self.connect("PUT", "/contact/task", Some(body)).await;
        started
            .ok(case, "StartTaskContact")["ContactId"]
            .as_str()
            .expect("a ContactId")
            .to_string()
    }

    /// The attributes `GetContactAttributes` reports for one contact, as a plain map.
    async fn contact_attributes(
        &self,
        case: &str,
        instance_id: &str,
        contact_id: &str,
    ) -> BTreeMap<String, String> {
        let answer = self
            .connect(
                "GET",
                &format!("/contact/attributes/{instance_id}/{contact_id}"),
                None,
            )
            .await;
        let reported = answer.ok(case, "GetContactAttributes")["Attributes"].clone();
        assert!(
            reported.is_object(),
            "case {case:?}: GetContactAttributes carries its Attributes map, got {}",
            answer.body
        );
        reported
            .as_object()
            .expect("a map")
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value.as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// The attributes the contact holds once the flow has recorded `marker`: looked at again
    /// until it is there, or until [`DEADLINE`] passes.
    async fn attributes_once_the_flow_branched(
        &self,
        case: &str,
        instance_id: &str,
        contact_id: &str,
        marker: &str,
    ) -> BTreeMap<String, String> {
        let until = Instant::now() + DEADLINE;
        loop {
            let reported = self.contact_attributes(case, instance_id, contact_id).await;
            if reported.contains_key(marker) || Instant::now() >= until {
                return reported;
            }
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The profiles Customer Profiles' own `SearchProfiles` finds in `domain_name` under
    /// `(key, value)`.
    async fn searched_profiles(
        &self,
        case: &str,
        domain_name: &str,
        key: &str,
        value: &str,
    ) -> Vec<Value> {
        let answer = self
            .profiles(
                "POST",
                &format!("/domains/{domain_name}/profiles/search"),
                Some(json!({ "KeyName": key, "Values": [value] })),
            )
            .await;
        answer.ok(case, "SearchProfiles")["Items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// `CreateProfile` straight through Customer Profiles' own surface, handed back as its
    /// `ProfileId` — the profiles a lookup row stages.
    async fn given_profile(&self, case: &str, domain_name: &str, body: Value) -> String {
        let created = self
            .profiles("POST", &format!("/domains/{domain_name}/profiles"), Some(body))
            .await;
        created
            .ok(case, "CreateProfile")["ProfileId"]
            .as_str()
            .expect("a ProfileId")
            .to_string()
    }
}

/// One `UpdateContactAttributes` action writing `attributes` and ending the flow there.
fn record(identifier: &str, attributes: Value) -> String {
    format!(
        r#"{{"Identifier":"{identifier}","Type":"UpdateContactAttributes",
           "Parameters":{{"Attributes":{attributes}}}}}"#
    )
}

/// A flow whose first action is the Customer Profiles block `block` of type `kind`, carrying
/// `data`, with a success branch recording `branch=success` and a catch-all error branch
/// recording `branch=error`.
fn profile_block_flow(kind: &str, data: Value) -> String {
    format!(
        r#"{{"Version":"2019-10-30","StartAction":"block","Actions":[
            {{"Identifier":"block","Type":"{kind}","Parameters":{{"ProfileRequestData":{data}}},
             "Transitions":{{"NextAction":"ok","Errors":[
                {{"NextAction":"bad","ErrorType":"NoMatchingError"}}]}}}},
            {ok},{bad}]}}"#,
        ok = record("ok", json!({"branch": "success", "profile": "$.Customer.ProfileId"})),
        bad = record("bad", json!({"branch": "error"})),
    )
}

/// How the instance a row runs on is integrated with Customer Profiles.
#[derive(Debug, Clone, Copy)]
enum Integration {
    /// Integrated with a domain Amazon Connect can use.
    Usable,
    /// Integrated with a domain whose name lacks the prefix Amazon Connect requires.
    UnprefixedDomain,
    /// Not integrated with any domain at all.
    None,
}

/// A create block writes its profile into the domain the instance is integrated with and takes
/// its success branch; it takes its error branch whenever it cannot — no domain, a domain
/// Amazon Connect cannot use, or a value Customer Profiles refuses — and then leaves no profile
/// behind.
#[tokio::test]
async fn a_create_block_writes_its_profile_or_takes_the_branch_for_why_it_could_not() {
    let over_bound = "x".repeat(MAX_PROFILE_VALUE + 1);
    // (case, how the instance is integrated, the City the block carries, the branch taken,
    //  whether a profile was written)
    let cases: Vec<(&str, Integration, String, &str, bool)> = vec![
        (
            "a usable domain and a city inside the bound",
            Integration::Usable,
            "x".repeat(MAX_PROFILE_VALUE),
            "success",
            true,
        ),
        (
            "a usable domain and a short city",
            Integration::Usable,
            "Seattle".to_string(),
            "success",
            true,
        ),
        (
            "a city one character past the bound",
            Integration::Usable,
            over_bound.clone(),
            "error",
            false,
        ),
        (
            "no integration at all",
            Integration::None,
            "Seattle".to_string(),
            "error",
            false,
        ),
        (
            "a domain named outside the prefix Amazon Connect requires",
            Integration::UnprefixedDomain,
            "Seattle".to_string(),
            "error",
            false,
        ),
    ];
    for (case, integration, city, branch, written) in cases {
        let emulator = emulator();
        let (instance_id, instance_arn) = emulator.given_instance(case).await;
        let usable = format!("{CONNECT_DOMAIN_PREFIX}flowtest");
        let domain = match integration {
            Integration::Usable => {
                emulator
                    .given_domain(case, &usable, Some(&instance_arn))
                    .await;
                usable.clone()
            }
            Integration::UnprefixedDomain => {
                let unprefixed = "profiles-flowtest".to_string();
                emulator
                    .given_domain(case, &unprefixed, Some(&instance_arn))
                    .await;
                unprefixed
            }
            Integration::None => {
                emulator.given_domain(case, &usable, None).await;
                usable.clone()
            }
        };
        let phone = "+15550100";
        let content = profile_block_flow(
            "CreateCustomerProfile",
            json!({"FirstName": "Ada", "PhoneNumber": "$.Attributes.phone", "City": city}),
        );
        let flow_id = emulator.given_flow(case, &instance_id, &content).await;
        let contact_id = emulator
            .started_contact(case, &instance_id, &flow_id, json!({ "phone": phone }))
            .await;
        let reported = emulator
            .attributes_once_the_flow_branched(case, &instance_id, &contact_id, BRANCH)
            .await;
        assert_eq!(
            reported.get(BRANCH).map(String::as_str),
            Some(branch),
            "case {case:?}: expected the flow to take the {branch} branch, got {reported:?}"
        );
        let found = emulator
            .searched_profiles(case, &domain, "_phone", phone)
            .await;
        assert_eq!(
            found.len(),
            usize::from(written),
            "case {case:?}: expected {} profile(s) in {domain}, got {found:?}",
            usize::from(written)
        );
        if !written {
            continue;
        }
        let profile_id = reported.get("profile").cloned().unwrap_or_default();
        assert_eq!(
            found[0]["ProfileId"].as_str(),
            Some(profile_id.as_str()),
            "case {case:?}: the flow publishes the profile it created, got {reported:?} and \
             {found:?}"
        );
        assert_eq!(
            found[0]["Address"]["City"].as_str(),
            Some(city.as_str()),
            "case {case:?}: the domain holds the city the block carried, got {found:?}"
        );
    }
}

/// A lookup block routes on how many profiles it matched: none, exactly one — whose members the
/// rest of the flow can reference — or more than one.
#[tokio::test]
async fn a_lookup_block_routes_on_how_many_profiles_it_matched() {
    // (case, how many profiles carry the number looked up, the outcome the flow records)
    let cases: Vec<(&str, usize, &str)> = vec![
        ("no profile carries it", 0, "none"),
        ("exactly one profile carries it", 1, "found"),
        ("two profiles carry it", 2, "several"),
        ("three profiles carry it", 3, "several"),
    ];
    let content = r#"{"Version":"2019-10-30","StartAction":"look-up","Actions":[
        {"Identifier":"look-up","Type":"GetCustomerProfile",
         "Parameters":{"ProfileRequestData":{"PhoneNumber":"$.Attributes.phone"}},
         "Transitions":{"NextAction":"found","Errors":[
            {"NextAction":"none","ErrorType":"NoneFoundError"},
            {"NextAction":"several","ErrorType":"MultipleFoundError"}]}},
        {"Identifier":"found","Type":"UpdateContactAttributes",
         "Parameters":{"Attributes":{"outcome":"found","who":"$.Customer.FirstName"}}},
        {"Identifier":"none","Type":"UpdateContactAttributes",
         "Parameters":{"Attributes":{"outcome":"none"}}},
        {"Identifier":"several","Type":"UpdateContactAttributes",
         "Parameters":{"Attributes":{"outcome":"several"}}}]}"#;
    for (case, staged, outcome) in cases {
        let emulator = emulator();
        let (instance_id, instance_arn) = emulator.given_instance(case).await;
        let domain = format!("{CONNECT_DOMAIN_PREFIX}flowtest");
        emulator
            .given_domain(case, &domain, Some(&instance_arn))
            .await;
        let phone = "+15550100";
        for index in 0..staged {
            emulator
                .given_profile(
                    case,
                    &domain,
                    json!({
                        "FirstName": "Ada",
                        "LastName": format!("Lovelace{index}"),
                        "PhoneNumber": phone,
                    }),
                )
                .await;
        }
        let flow_id = emulator.given_flow(case, &instance_id, content).await;
        let contact_id = emulator
            .started_contact(case, &instance_id, &flow_id, json!({ "phone": phone }))
            .await;
        let reported = emulator
            .attributes_once_the_flow_branched(case, &instance_id, &contact_id, OUTCOME)
            .await;
        assert_eq!(
            reported.get(OUTCOME).map(String::as_str),
            Some(outcome),
            "case {case:?}: expected the flow to record {outcome:?}, got {reported:?}"
        );
        if outcome == "found" {
            assert_eq!(
                reported.get("who").map(String::as_str),
                Some("Ada"),
                "case {case:?}: the found profile's own member is referenceable, got {reported:?}"
            );
        }
    }
}

/// An update block writes through to the profile it addresses, and leaves that profile exactly
/// as it was when Customer Profiles refuses the value the block carried.
#[tokio::test]
async fn an_update_block_leaves_the_profile_as_it_was_when_its_value_is_refused() {
    // (case, the first name the block carries, the branch taken, the first name the domain holds
    //  afterwards)
    let cases: Vec<(&str, String, &str, String)> = vec![
        (
            "a first name inside the bound",
            "Grace".to_string(),
            "success",
            "Grace".to_string(),
        ),
        (
            "a first name at the bound",
            "x".repeat(MAX_PROFILE_VALUE),
            "success",
            "x".repeat(MAX_PROFILE_VALUE),
        ),
        (
            "a first name one character past the bound",
            "x".repeat(MAX_PROFILE_VALUE + 1),
            "error",
            "Ada".to_string(),
        ),
    ];
    for (case, written, branch, held) in cases {
        let emulator = emulator();
        let (instance_id, instance_arn) = emulator.given_instance(case).await;
        let domain = format!("{CONNECT_DOMAIN_PREFIX}flowtest");
        emulator
            .given_domain(case, &domain, Some(&instance_arn))
            .await;
        let phone = "+15550100";
        let profile_id = emulator
            .given_profile(
                case,
                &domain,
                json!({ "FirstName": "Ada", "PhoneNumber": phone }),
            )
            .await;
        let content = profile_block_flow(
            "UpdateCustomerProfile",
            json!({"ProfileId": "$.Attributes.profileId", "FirstName": written}),
        );
        let flow_id = emulator.given_flow(case, &instance_id, &content).await;
        let contact_id = emulator
            .started_contact(
                case,
                &instance_id,
                &flow_id,
                json!({ "profileId": profile_id.clone() }),
            )
            .await;
        let reported = emulator
            .attributes_once_the_flow_branched(case, &instance_id, &contact_id, BRANCH)
            .await;
        assert_eq!(
            reported.get(BRANCH).map(String::as_str),
            Some(branch),
            "case {case:?}: expected the flow to take the {branch} branch, got {reported:?}"
        );
        let found = emulator
            .searched_profiles(case, &domain, "_profileId", &profile_id)
            .await;
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: the staged profile is still the one profile, got {found:?}"
        );
        assert_eq!(
            found[0]["FirstName"].as_str(),
            Some(held.as_str()),
            "case {case:?}: expected the domain to hold the first name {held:?}, got {found:?}"
        );
    }
}
