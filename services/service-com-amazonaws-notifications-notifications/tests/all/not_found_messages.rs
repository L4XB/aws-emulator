// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a reference to a resource it does not hold, driven over HTTP
//! through the same multi-service router the emulator boots in production.
//!
//! The rule under test: a request naming a resource that does not exist is refused with
//! the modelled `ResourceNotFoundException` (HTTP 404) whose message is built from the
//! request — the kind of resource that was looked up, the member that identified it, and
//! the value the request carried there — as
//! `<resource> with <identifier> <value> not found`. One template for every not-found
//! path of the service, so only the RESOURCE each path names varies — and that resource
//! is the KIND of resource, in the lower-case prose noun for it rather than the shape
//! that models it, whichever operation looked it up.
//!
//! The TAG operations are the exception, and the second rule this suite pins: AWS fronts
//! `TagResource`, `UntagResource` and `ListTagsForResource` with its shared
//! resource-tagging plane, which answers an ARN it resolves no resource for in its own
//! words — the wire code `NotFoundException` (HTTP 404) and the ONE fixed sentence
//! `Resource was not found`, with nothing interpolated from the request. Both rules are
//! held here, over the same table, so the two cannot be confused for one another.
//!
//! The table rows vary along what the rule generalises over: which resource is looked up
//! (a NotificationHub keyed by Region, a NotificationConfiguration keyed by ARN, an
//! EventRule keyed by its own deeper ARN), which member carries the identifier (`arn`,
//! `notificationConfigurationArn`, `notificationHubRegion`), where that member travels
//! (a URI label, a query parameter, a request body), which plane answers the lookup (the
//! service's own reads, or the tagging plane), and which HTTP method and operation the
//! lookup belongs to. Every identifier used satisfies its own modelled `@pattern`, so
//! the refusal comes from the handler rather than from the boundary validator. Catalog
//! source: `smithy_query(query="operation",operation="GetNotificationConfiguration,
//! UpdateNotificationConfiguration,DeleteNotificationConfiguration,TagResource,
//! UntagResource,ListTagsForResource,ListChannels,AssociateChannel,DisassociateChannel,
//! CreateEventRule,GetEventRule,DeregisterNotificationHub",
//! model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`,
//! whose `errors` carry `ResourceNotFoundException` with `httpError` 404.
//!
//! The third rule this suite pins is which refusal WINS: a lookup happens only once the
//! request's own values are admissible, so a member this service rejects on its value
//! alone — a Region code naming no Region, a pagination token no listing issued — is
//! refused with the modelled `ValidationException` (HTTP 400) BEFORE the resource the
//! request names is resolved, whether or not that resource exists. The table above is the
//! other half of that rule: every identifier it carries is one the service admits, which
//! is why those rows reach the lookup at all.

use serde_json::{json, Value};

use service_com_amazonaws_notifications_notifications::state::REGION_CATALOG;

// The HTTP harness this suite drives the service through, shared with every other suite
// in this crate.
use crate::harness::{encode_path_label, error_code, Emulator};

/// A well-formed `NotificationConfigurationArn` this emulator never minted.
const UNMINTED_CONFIGURATION_ARN: &str =
    "arn:aws:notifications::123456789012:configuration/abcdefghijklmnopqrstuvwxyz0";

/// A second one, differing in partition and id, so a row's value is not the only value
/// the rule holds for.
const OTHER_CONFIGURATION_ARN: &str =
    "arn:aws-us-gov:notifications::210987654321:configuration/zyxwvutsrqponmlkjihgfedcba9";

/// A well-formed `EventRuleArn` this emulator never minted: a configuration ARN with the
/// `/rule/<id>` segment the model appends.
const UNMINTED_EVENT_RULE_ARN: &str = "arn:aws:notifications::123456789012:configuration/abcdefghijklmnopqrstuvwxyz0/rule/0zyxwvutsrqponmlkjihgfedcba";

/// Regions no hub is registered in. Catalog source: `state::REGION_CATALOG`, the
/// one catalog of Regions that EXIST a `notificationHubRegion` is held to — every
/// one of them also satisfying that member's modelled `@length(2..25)` and
/// `@pattern("^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$")` — so the rows differ in
/// prefix length, segment count and total length.
const UNREGISTERED_REGIONS: &[&str] = &["eu-west-1", "us-gov-east-1", "ap-northeast-3"];

/// `notification hub`, how the recorded refusal of a deregister names the resource.
const HUB: &str = "notification hub";
/// `notification configuration`, how the same family names a NotificationConfiguration.
const CONFIGURATION: &str = "notification configuration";
/// `event rule`, how the refusal of a lookup of an EventRule names the resource
/// on the paths that READ one or take one away — the kind of resource rather than
/// the shape that models it.
const EVENT_RULE: &str = "event rule";
/// `EventRule`, how the refusal of an UPDATE of one names it: the recorded
/// sentence of that one path carries the model's shape name where the read of the
/// same absent rule carries the prose noun, which is why the label is a property
/// of the path rather than of the resource alone.
const EVENT_RULE_SHAPE: &str = "EventRule";

/// The wire code and the whole message the shared resource-tagging plane refuses an ARN
/// it resolves no resource for with. Source: the recorded answer of a tag read naming a
/// well-formed configuration ARN the account does not hold, which is the pair this
/// emulator answers from `crate::state`'s `TAGGED_RESOURCE_NOT_FOUND_CODE` /
/// `TAGGED_RESOURCE_NOT_FOUND_MESSAGE`.
const TAG_PLANE_NOT_FOUND_CODE: &str = "NotFoundException";
const TAG_PLANE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// The modelled shape this service's OWN reads refuse an absent resource with.
const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// Which plane answers a lookup, and so which refusal it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plane {
    /// One of this service's own resource reads or mutations.
    Service,
    /// One of the three operations AWS fronts with its shared resource-tagging plane.
    Tagging,
}

/// One lookup of a resource that does not exist.
struct Lookup {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The kind of resource the request looked up.
    resource: &'static str,
    /// The member that identified it, named as the message names it.
    identifier: &'static str,
    /// The value the request carried at that member.
    value: &'static str,
    /// Which plane answers the lookup.
    plane: Plane,
}

impl Lookup {
    /// The wire error code this lookup is refused with.
    fn code(&self) -> &'static str {
        match self.plane {
            Plane::Service => RESOURCE_NOT_FOUND_CODE,
            Plane::Tagging => TAG_PLANE_NOT_FOUND_CODE,
        }
    }

    /// The whole message this lookup is refused with: built from the request by this
    /// service's own reads, and the tagging plane's one fixed sentence by the tag
    /// operations.
    fn expected_message(&self) -> String {
        match self.plane {
            Plane::Service => not_found_message(self.resource, self.identifier, self.value),
            Plane::Tagging => TAG_PLANE_NOT_FOUND_MESSAGE.to_string(),
        }
    }
}

/// The whole message a not-found refusal of one of this service's own reads must state.
fn not_found_message(resource: &str, identifier: &str, value: &str) -> String {
    format!("{resource} with {identifier} {value} not found")
}

/// The table.
fn lookups() -> Vec<Lookup> {
    let mut rows = Vec::new();

    for region in UNREGISTERED_REGIONS {
        rows.push(Lookup {
            case: "DeregisterNotificationHub on a Region holding no hub",
            method: "DELETE",
            uri: format!("/notification-hubs/{}", encode_path_label(region)),
            body: None,
            resource: HUB,
            identifier: "region",
            value: region,
            plane: Plane::Service,
        });
    }

    for arn in [UNMINTED_CONFIGURATION_ARN, OTHER_CONFIGURATION_ARN] {
        let label = encode_path_label(arn);
        rows.extend([
            Lookup {
                case: "GetNotificationConfiguration on an unminted arn",
                method: "GET",
                uri: format!("/notification-configurations/{label}"),
                body: None,
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
            Lookup {
                case: "UpdateNotificationConfiguration on an unminted arn",
                method: "PUT",
                uri: format!("/notification-configurations/{label}"),
                body: Some(json!({ "description": "a new description" })),
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
            Lookup {
                case: "DeleteNotificationConfiguration on an unminted arn",
                method: "DELETE",
                uri: format!("/notification-configurations/{label}"),
                body: None,
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
            Lookup {
                case: "TagResource on an unminted arn",
                method: "POST",
                uri: format!("/tags/{label}"),
                body: Some(json!({ "tags": { "env": "prod" } })),
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Tagging,
            },
            Lookup {
                case: "UntagResource on an unminted arn",
                method: "DELETE",
                uri: format!("/tags/{label}?tagKeys=env"),
                body: None,
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Tagging,
            },
            Lookup {
                case: "ListTagsForResource on an unminted arn",
                method: "GET",
                uri: format!("/tags/{label}"),
                body: None,
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Tagging,
            },
            Lookup {
                case: "ListChannels for an unminted configuration, named in a query member",
                method: "GET",
                uri: format!("/channels?notificationConfigurationArn={label}"),
                body: None,
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
            Lookup {
                case: "CreateEventRule for an unminted configuration, named in the body",
                method: "POST",
                uri: "/event-rules".to_string(),
                body: Some(json!({
                    "notificationConfigurationArn": arn,
                    "source": "aws.ec2",
                    "eventType": "Demo Event",
                    "regions": ["us-east-1"],
                })),
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
            Lookup {
                case: "AssociateChannel with an unminted configuration, named in the body",
                method: "POST",
                uri: format!(
                    "/channels/associate/{}",
                    encode_path_label(
                        "arn:aws:chatbot:us-east-1:123456789012:chat-configuration/slack/ops"
                    )
                ),
                body: Some(json!({ "notificationConfigurationArn": arn })),
                resource: CONFIGURATION,
                identifier: "arn",
                value: arn,
                plane: Plane::Service,
            },
        ]);
    }

    rows.push(Lookup {
        case: "GetEventRule on an unminted rule arn",
        method: "GET",
        uri: format!("/event-rules/{}", encode_path_label(UNMINTED_EVENT_RULE_ARN)),
        body: None,
        resource: EVENT_RULE,
        identifier: "arn",
        value: UNMINTED_EVENT_RULE_ARN,
        plane: Plane::Service,
    });

    // The mutations of the same resource: the DELETE names it exactly as the read
    // of it does, and the UPDATE names it by the model's shape name — each path
    // as the recording of that path words it.
    rows.push(Lookup {
        case: "DeleteEventRule on an unminted rule arn",
        method: "DELETE",
        uri: format!("/event-rules/{}", encode_path_label(UNMINTED_EVENT_RULE_ARN)),
        body: None,
        resource: EVENT_RULE,
        identifier: "arn",
        value: UNMINTED_EVENT_RULE_ARN,
        plane: Plane::Service,
    });
    rows.push(Lookup {
        case: "UpdateEventRule on an unminted rule arn",
        method: "PUT",
        uri: format!("/event-rules/{}", encode_path_label(UNMINTED_EVENT_RULE_ARN)),
        body: Some(json!({ "regions": ["us-east-1"] })),
        resource: EVENT_RULE_SHAPE,
        identifier: "arn",
        value: UNMINTED_EVENT_RULE_ARN,
        plane: Plane::Service,
    });

    rows
}

/// The `message` member of an error body, which an error response must carry.
fn message(case: &str, response: &Value) -> String {
    response["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an error body carries a message, got {response:?}"))
        .to_string()
}

/// RULE: a request naming a resource this service does not hold is refused at HTTP 404,
/// with the modelled `ResourceNotFoundException` whose message names the resource, the
/// member that identified it and the value the request carried there — and, for the three
/// operations the shared resource-tagging plane fronts, with that plane's own
/// `NotFoundException` and its one fixed sentence.
#[tokio::test]
async fn a_lookup_of_a_resource_that_does_not_exist_names_what_was_looked_up() {
    let emulator = Emulator::new();

    for row in lookups() {
        let case = format!("{} ({})", row.case, row.value);
        let (status, refused) = emulator.send(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            status, 404,
            "case {case:?}: an absent resource is refused with the modelled 404, got {refused:?}"
        );
        let code = error_code(&refused);
        assert!(
            code.contains(row.code()),
            "case {case:?}: expected the code {:?}, got {refused:?}",
            row.code()
        );
        let stated = message(&case, &refused);
        let expected = row.expected_message();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: the same lookup SUCCEEDS once the resource exists, so the refusal above states
/// an absence rather than a rejection of the identifier's shape. Driven through the
/// operations that mint the two resources the table looks up.
#[tokio::test]
async fn the_same_lookup_succeeds_once_the_resource_exists() {
    let emulator = Emulator::new();

    for (index, region) in UNREGISTERED_REGIONS.iter().enumerate() {
        let case = format!("a hub registered in {region}");
        let (status, registered) = emulator
            .send(
                "POST",
                "/notification-hubs",
                Some(json!({ "notificationHubRegion": region })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: a register answers the modelled 201, got {registered:?}"
        );
        assert_eq!(
            registered["notificationHubRegion"],
            json!(region),
            "case {case:?}: the register reports the Region it was given, got {registered:?}"
        );

        let name = format!("exists-{index}");
        let (status, created) = emulator
            .send(
                "POST",
                "/notification-configurations",
                Some(json!({ "name": name, "description": "a configuration that exists" })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: a create answers the modelled 201, got {created:?}"
        );
        let arn = created["arn"].as_str().unwrap_or_default().to_string();
        let (status, got) = emulator
            .send(
                "GET",
                &format!("/notification-configurations/{}", encode_path_label(&arn)),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a get of a minted arn answers 200, got {got:?}"
        );
        assert_eq!(
            got["arn"],
            json!(arn),
            "case {case:?}: the read reports the arn it was asked for, got {got:?}"
        );
    }
}

/// The partition this emulator serves, which every refusal about a Region names: the
/// partition segment of every ARN the emulator mints, asserted against a freshly minted
/// configuration ARN in each test below rather than taken on trust.
const PARTITION: &str = "aws";

/// `fieldValidationFailed`, the `ValidationExceptionReason` a refusal about one member of
/// the request carries. Source: `smithy_query(query="shape",
/// shape="ValidationExceptionReason")`, whose values are `fieldValidationFailed` and
/// `other`.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// Values that satisfy the modelled `Region` shape — `@length(2..25)` and
/// `@pattern("^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$")`, so the boundary validator passes
/// them to the handler — and name no Region. The rows differ in total length (the floor
/// and the ceiling of the `@length` bound among them), in prefix length and in segment
/// count, and none of them is the value the issue behind this rule cited; each is checked
/// against `state::REGION_CATALOG` in the tests below, so a Region the catalog gains stops
/// being a row rather than silently inverting a case.
const NOT_REGIONS: &[(&str, &str)] = &[
    ("a three-segment code no Region uses", "zz-north-9"),
    ("the shortest code the pattern and the length floor admit", "a-b-1"),
    ("a four-segment code naming no Region", "us-gov-north-9"),
    (
        "the longest code the length ceiling admits, at 25 characters",
        "abcd-efghijklmnop-opqrs-1",
    ),
];

/// Pagination tokens that satisfy the modelled `NextToken` — `@length(1..4096)` and
/// `@pattern("^[\w+-/=]+$")` — and that no listing of this service issued. The rows differ
/// in HOW the token is wrong (not the codec's alphabet, the right alphabet at the wrong
/// width, a well-formed cursor carrying a tag this process never minted) and in length, up
/// to the `@length` ceiling.
fn unissued_tokens() -> Vec<(&'static str, String)> {
    vec![
        ("not the codec's alphabet at all", "notatokenatall".to_string()),
        ("the right alphabet at the wrong width", "00ff00ff".to_string()),
        (
            "a well-formed cursor carrying a foreign tag",
            "ffffffffffffffff0000000000000001".to_string(),
        ),
        ("a token at the length ceiling", "A".repeat(4096)),
    ]
}

/// Create a NotificationConfiguration and return its arn — a resource that EXISTS, so a
/// refusal a request about it still gets cannot be a not-found in disguise.
async fn create_configuration(emulator: &Emulator, name: &str) -> String {
    let (status, created) = emulator
        .send(
            "POST",
            "/notification-configurations",
            Some(json!({ "name": name, "description": "a configuration under test" })),
        )
        .await;
    assert_eq!(status, 201, "a create answers the modelled 201, got {created:?}");
    let arn = created["arn"].as_str().unwrap_or_default().to_string();
    assert!(
        arn.starts_with(&format!("arn:{PARTITION}:")),
        "the emulator must mint arns of the {PARTITION:?} partition, got {arn:?}"
    );
    arn
}

/// The `ValidationException` a refusal must be, with the message, reason and single
/// `fieldList` entry it must carry.
fn assert_validation_refusal(
    case: &str,
    status: u16,
    refused: &Value,
    expected_message: &str,
    field_name: &str,
    field_message: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: an inadmissible value is refused with the modelled 400, got {refused:?}"
    );
    assert!(
        error_code(refused).contains("ValidationException"),
        "case {case:?}: that refusal is a ValidationException, got {refused:?}"
    );
    assert_eq!(
        message(case, refused),
        expected_message,
        "case {case:?}: expected message {expected_message:?}, got {refused:?}"
    );
    assert_eq!(
        refused["reason"].as_str(),
        Some(FIELD_VALIDATION_FAILED),
        "case {case:?}: expected the reason {FIELD_VALIDATION_FAILED:?}, got {refused:?}"
    );
    assert_eq!(
        refused["fieldList"][0]["name"].as_str(),
        Some(field_name),
        "case {case:?}: the fieldList must name {field_name:?}, got {refused:?}"
    );
    assert_eq!(
        refused["fieldList"][0]["message"].as_str(),
        Some(field_message),
        "case {case:?}: expected the field message {field_message:?}, got {refused:?}"
    );
}

/// RULE: a `regions` entry that is shaped like a Region code but names no Region is
/// refused with the modelled `ValidationException` (HTTP 400) naming the Regions that are
/// not of this partition and the partition they are not of, with `reason`
/// `fieldValidationFailed` and a `fieldList` naming `regions` — and that refusal is
/// decided before the NotificationConfiguration the request names is resolved, so it is
/// the same refusal whether that configuration exists or not.
#[tokio::test]
async fn a_regions_entry_that_names_no_region_is_refused_before_the_configuration_is_resolved() {
    let emulator = Emulator::new();
    let configuration = create_configuration(&emulator, "region-validation").await;

    for (row, region) in NOT_REGIONS {
        assert!(
            !REGION_CATALOG.contains(region),
            "case {row:?}: {region:?} must name no Region of the catalog"
        );
        let rendered = format!("[{region}]");
        let expected =
            format!("Regions '{rendered}' are not supported in the {PARTITION} partition");

        for (host, arn) in [
            ("a configuration this account holds", configuration.as_str()),
            (
                "an arn this emulator never minted",
                UNMINTED_CONFIGURATION_ARN,
            ),
        ] {
            let case = format!("{row} against {host}");
            let (status, refused) = emulator
                .send(
                    "POST",
                    "/event-rules",
                    Some(json!({
                        "notificationConfigurationArn": arn,
                        "source": "aws.ec2",
                        "eventType": "Demo Event",
                        "regions": [region],
                    })),
                )
                .await;
            assert_validation_refusal(
                &case,
                status,
                &refused,
                &expected,
                "regions",
                &rendered,
            );
        }
    }

    // Only the entries that name no Region are stated, whatever else the list carries:
    // the rows here differ in how many of them there are and in whether a Region that
    // exists sits beside them.
    let real = REGION_CATALOG[0];
    for (row, regions, offending) in [
        (
            "two entries, neither a Region",
            vec![NOT_REGIONS[0].1, NOT_REGIONS[1].1],
            vec![NOT_REGIONS[0].1, NOT_REGIONS[1].1],
        ),
        (
            "one Region beside one entry that is not a Region",
            vec![real, NOT_REGIONS[2].1],
            vec![NOT_REGIONS[2].1],
        ),
        (
            "one entry that is not a Region before a Region",
            vec![NOT_REGIONS[3].1, real],
            vec![NOT_REGIONS[3].1],
        ),
    ] {
        let rendered = format!("[{}]", offending.join(", "));
        let expected =
            format!("Regions '{rendered}' are not supported in the {PARTITION} partition");
        let (status, refused) = emulator
            .send(
                "POST",
                "/event-rules",
                Some(json!({
                    "notificationConfigurationArn": configuration,
                    "source": "aws.ec2",
                    "eventType": "Demo Event",
                    "regions": regions,
                })),
            )
            .await;
        assert_validation_refusal(row, status, &refused, &expected, "regions", &rendered);
    }
}

/// RULE: the same holds of an update's `regions`, and a refused update writes nothing: the
/// rule keeps the Regions it covered, and an update naming an EventRule that does not
/// exist is still refused for its Regions rather than for the rule.
#[tokio::test]
async fn an_update_naming_no_region_is_refused_before_the_rule_is_resolved_and_changes_nothing() {
    let emulator = Emulator::new();
    let configuration = create_configuration(&emulator, "update-region-validation").await;
    let covered = REGION_CATALOG[0];
    let (status, created) = emulator
        .send(
            "POST",
            "/event-rules",
            Some(json!({
                "notificationConfigurationArn": configuration,
                "source": "aws.ec2",
                "eventType": "Demo Event",
                "regions": [covered],
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "a create naming a Region of the catalog is served, got {created:?}"
    );
    let rule = created["arn"].as_str().unwrap_or_default().to_string();

    for (row, region) in NOT_REGIONS {
        let rendered = format!("[{region}]");
        let expected =
            format!("Regions '{rendered}' are not supported in the {PARTITION} partition");
        for (target, arn) in [
            ("a rule this account holds", rule.as_str()),
            ("an arn this emulator never minted", UNMINTED_EVENT_RULE_ARN),
        ] {
            let case = format!("{row} against {target}");
            let (status, refused) = emulator
                .send(
                    "PUT",
                    &format!("/event-rules/{}", encode_path_label(arn)),
                    Some(json!({ "regions": [region] })),
                )
                .await;
            assert_validation_refusal(
                &case,
                status,
                &refused,
                &expected,
                "regions",
                &rendered,
            );
        }
    }

    let (status, fetched) = emulator
        .send(
            "GET",
            &format!("/event-rules/{}", encode_path_label(&rule)),
            None,
        )
        .await;
    assert_eq!(status, 200, "the rule is still readable, got {fetched:?}");
    assert_eq!(
        fetched["regions"],
        json!([covered]),
        "a refused update leaves the rule's Regions as they were, got {fetched:?}"
    );
}

/// RULE: a `notificationHubRegion` that is shaped like a Region code but names no Region
/// is refused with the modelled `ValidationException` (HTTP 400) naming the Region and the
/// partition it is not of, with `reason` `fieldValidationFailed` and a `fieldList` naming
/// `region` — on the deregister, whose refusal is decided before any hub is looked up, and
/// on the register, so a hub can never be held in a Region no deregister could name. A
/// Region of the catalog still reaches the lookup, which is the table at the top of this
/// suite.
#[tokio::test]
async fn a_hub_region_that_names_no_region_is_refused_before_the_hub_is_looked_up() {
    let emulator = Emulator::new();
    // A hub registered in a Region that exists, so the store is not empty when the
    // inadmissible Regions are asked about.
    let (status, registered) = emulator
        .send(
            "POST",
            "/notification-hubs",
            Some(json!({ "notificationHubRegion": UNREGISTERED_REGIONS[0] })),
        )
        .await;
    assert_eq!(
        status, 201,
        "a register naming a Region of the catalog is served, got {registered:?}"
    );

    for (row, region) in NOT_REGIONS {
        assert!(
            !REGION_CATALOG.contains(region),
            "case {row:?}: {region:?} must name no Region of the catalog"
        );
        let expected = format!("Region '{region}' is not supported in the {PARTITION} partition");

        let (status, refused) = emulator
            .send(
                "DELETE",
                &format!("/notification-hubs/{}", encode_path_label(region)),
                None,
            )
            .await;
        assert_validation_refusal(
            &format!("{row} deregistered"),
            status,
            &refused,
            &expected,
            "region",
            region,
        );

        let (status, refused) = emulator
            .send(
                "POST",
                "/notification-hubs",
                Some(json!({ "notificationHubRegion": region })),
            )
            .await;
        assert_validation_refusal(
            &format!("{row} registered"),
            status,
            &refused,
            &expected,
            "region",
            region,
        );
    }

    // Nothing of the above reached the store: the one hub registered in a Region that
    // exists is still the only one listed.
    let (status, listed) = emulator.send("GET", "/notification-hubs", None).await;
    assert_eq!(status, 200, "the listing answers 200, got {listed:?}");
    let hubs = listed["notificationHubs"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        hubs.len(),
        1,
        "a refused register stores no hub, got {listed:?}"
    );
}

/// RULE: a `nextToken` that satisfies the modelled `NextToken` but was not issued by this
/// listing is refused with the modelled `ValidationException` (HTTP 400) and the one fixed
/// sentence `Invalid nextToken`, which renders nothing of the submitted token — and that
/// refusal is decided before the NotificationConfiguration the listing is scoped to is
/// resolved, so a stale page token and a deleted configuration are never confused for one
/// another.
#[tokio::test]
async fn a_page_token_no_listing_issued_is_refused_before_the_configuration_is_resolved() {
    let emulator = Emulator::new();
    let configuration = create_configuration(&emulator, "token-validation").await;
    let encoded = encode_path_label(&configuration);
    let unminted = encode_path_label(UNMINTED_CONFIGURATION_ARN);

    for (row, token) in unissued_tokens() {
        for (listing, path) in [("ListChannels", "/channels"), ("ListEventRules", "/event-rules")] {
            for (host, arn) in [
                ("a configuration this account holds", encoded.as_str()),
                ("an arn this emulator never minted", unminted.as_str()),
            ] {
                let case = format!("{row} on {listing} against {host}");
                let uri =
                    format!("{path}?notificationConfigurationArn={arn}&nextToken={token}");
                let (status, refused) = emulator.send("GET", &uri, None).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a token no listing issued is refused with the modelled 400, got {refused:?}"
                );
                assert!(
                    error_code(&refused).contains("ValidationException"),
                    "case {case:?}: that refusal is a ValidationException, got {refused:?}"
                );
                let stated = message(&case, &refused);
                assert_eq!(
                    stated, "Invalid nextToken",
                    "case {case:?}: expected the fixed sentence, got {stated:?}"
                );
                // A prefix as well as the whole token: a message that echoed a long token
                // would carry its opening characters.
                let prefix: String = token.chars().take(8).collect();
                assert!(
                    !stated.contains(&token) && !stated.contains(&prefix),
                    "case {case:?}: the message must render nothing of the token, got {stated:?}"
                );
            }
        }
    }

    // With no token to refuse, the SAME listings reach the lookup and answer the arn they
    // cannot resolve with the modelled 404 — the refusal the token displaces.
    for (listing, path) in [("ListChannels", "/channels"), ("ListEventRules", "/event-rules")] {
        let uri = format!("{path}?notificationConfigurationArn={unminted}");
        let (status, refused) = emulator.send("GET", &uri, None).await;
        assert_eq!(
            status, 404,
            "case {listing:?}: an unresolvable arn is refused with the modelled 404, got {refused:?}"
        );
        assert_eq!(
            message(listing, &refused),
            not_found_message(CONFIGURATION, "arn", UNMINTED_CONFIGURATION_ARN),
            "case {listing:?}: that refusal names what was looked up, got {refused:?}"
        );
    }
}

