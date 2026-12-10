// SPDX-License-Identifier: CC0-1.0

//! The message-threading options of a configuration set, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this
//! service registered — through the shared harness in the sibling
//! [`crate::configuration_sets`] suite, so routing, deserialization, the handler and
//! serialization are all exercised.
//!
//! The rules these cases pin, from the shapes themselves
//! (`smithy_query(query="shape",shape="TrackingOptions,MessageThreading")` and
//! `smithy_query(query="shape",shape="UpdateConfigurationSetRequest")`):
//!
//! * a set's `TrackingOptions` configure the domain its tracking links are served from,
//!   the options its replies are threaded under, or both — "You must specify
//!   `CustomRedirectDomain`, `MessageThreading`, or both" — so a write that states neither
//!   is refused with the modelled 400 `BadRequestException` and stores nothing, and a
//!   write that states the threading options alone is stored and read back as it stands;
//! * a CREATE that states message threading states what SES needs to thread the replies:
//!   `Status` and `ReplyRuleSetArn` are each "required … when you create a configuration
//!   set that uses message threading", so a create omitting either is refused and the name
//!   it asked for stays free;
//! * `UpdateConfigurationSet` writes the threading options MEMBER-WISE — "You can specify
//!   only the message threading members that you want to change. [SES] does not change the
//!   members that you omit" — and changes neither the tracking domain nor the policy the
//!   set holds, since "to change the custom tracking domain, use
//!   `PutConfigurationSetTrackingOptions`".
//!
//! The tables span what the rules generalise over: which members of the tracking options
//! a write states (each alone, together, and none at all), both `FeatureStatus` values, an
//! empty value where the member documents one ("An empty value, or no value, means that
//! the local part has the token only"), a rule-set ARN in another Region and account, a
//! value outside the `Status` value set, a set that holds threading options already and
//! one that holds none, and the form of the name a refusal leaves free.

use serde_json::{json, Value};

use crate::configuration_sets::{Reply, Ses};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state;

/// Every value `FeatureStatus` declares, which `MessageThreading$Status` targets
/// (`smithy_query(query="shape",shape="FeatureStatus")`).
const FEATURE_STATUSES: [&str; 2] = ["ENABLED", "DISABLED"];

/// A Mail Manager rule-set ARN of the form `MailManagerRuleSetArn` admits
/// (`smithy_query(query="shape",shape="MessageThreading")`: pattern
/// `^arn:(aws|aws-[a-z-]+):ses:[a-z]{2,4}-[a-z-]+-[0-9]:[0-9]{1,20}:mailmanager-rule-set/rs-[a-z0-9]{24,62}$`).
fn rule_set_arn(region: &str, account: &str, id: &str) -> String {
    format!("arn:aws:ses:{region}:{account}:mailmanager-rule-set/rs-{id}")
}

/// The rule-set ARN most rows below thread their replies with.
fn default_rule_set_arn() -> String {
    rule_set_arn("us-east-1", "123456789012", "ha3fdq8xvt6kzrbnw9plj47m")
}

/// `UpdateConfigurationSet`'s route: `POST /v2/email/update-configuration-sets`, which
/// carries the `ConfigurationSetName` in the body.
async fn update_set(ses: &Ses, body: Value) -> Reply {
    ses.call("POST", "/v2/email/update-configuration-sets", Some(body))
        .await
}

/// What a refused write must answer.
///
/// A value the HANDLER reads is refused with this service's own sentence; a value outside
/// a constraint the MODEL binds is refused on the request boundary with the report the
/// framework words for it, which names the member path it failed at — the wording itself is
/// pinned by the sibling [`crate::boundary_validation_message`] suite, so a row here
/// asserts the modelled error and the member the report must name.
enum Refusal {
    Sentence(String),
    BoundaryReport(&'static str),
}

/// Assert that `reply` is the modelled 400 `BadRequestException` `refusal` describes.
fn assert_refused(case: &str, stated: &Value, reply: &Reply, refusal: &Refusal) {
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, "BadRequestException"),
        "case {case:?} ({stated}): expected 400 BadRequestException, got {} {:?} ({})",
        reply.status,
        reply.error_code(),
        reply.message()
    );
    match refusal {
        Refusal::Sentence(sentence) => assert_eq!(
            &reply.message(),
            sentence,
            "case {case:?} ({stated}): unexpected refusal sentence, got {:?}",
            reply.message()
        ),
        Refusal::BoundaryReport(path) => assert!(
            reply.message().contains(path),
            "case {case:?} ({stated}): expected the refusal to name {path:?}, got {:?}",
            reply.message()
        ),
    }
}

/// One row of the create table: the `TrackingOptions` the create states, and either the
/// object a read of the stored set must report or the refusal it must answer.
struct CreateCase {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// Whether the account has verified the tracking domain the row names, which a
    /// custom redirect domain requires.
    verified_domain: Option<&'static str>,
    /// The `TrackingOptions` object the create carries.
    tracking_options: Value,
    /// The `TrackingOptions` a read of the created set must report, or `None` where the
    /// create is refused.
    reported: Option<Value>,
    /// What the refusal must answer, for a row that is refused.
    refusal: Option<Refusal>,
}

/// The rows of the create table.
fn create_cases() -> Vec<CreateCase> {
    let arn = default_rule_set_arn();
    let mut rows = vec![
        CreateCase {
            case: "the threading options alone, with every member stated",
            verified_domain: None,
            tracking_options: json!({
                "MessageThreading": {
                    "Status": "ENABLED",
                    "ReplyToLocalPartPrefix": "support",
                    "ReplyToDisplayName": "Example Support",
                    "ReplyRuleSetArn": arn,
                },
            }),
            reported: Some(json!({
                "MessageThreading": {
                    "Status": "ENABLED",
                    "ReplyToLocalPartPrefix": "support",
                    "ReplyToDisplayName": "Example Support",
                    "ReplyRuleSetArn": arn,
                },
            })),
            refusal: None,
        },
        CreateCase {
            case: "the threading options beside a verified tracking domain and a policy",
            verified_domain: Some("click.example.com"),
            tracking_options: json!({
                "CustomRedirectDomain": "links.click.example.com",
                "HttpsPolicy": "REQUIRE",
                "MessageThreading": {
                    "Status": "DISABLED",
                    "ReplyRuleSetArn": rule_set_arn(
                        "eu-west-2",
                        "9876543210",
                        "k2mxq7bvzn5rtdc8wgpl6yhs4jf",
                    ),
                },
            }),
            reported: Some(json!({
                "CustomRedirectDomain": "links.click.example.com",
                "HttpsPolicy": "REQUIRE",
                "MessageThreading": {
                    "Status": "DISABLED",
                    "ReplyRuleSetArn": rule_set_arn(
                        "eu-west-2",
                        "9876543210",
                        "k2mxq7bvzn5rtdc8wgpl6yhs4jf",
                    ),
                },
            })),
            refusal: None,
        },
        CreateCase {
            case: "an EMPTY reply-to prefix, which the member documents as a value",
            verified_domain: None,
            tracking_options: json!({
                "MessageThreading": {
                    "Status": "ENABLED",
                    "ReplyToLocalPartPrefix": "",
                    "ReplyRuleSetArn": arn,
                },
            }),
            reported: Some(json!({
                "MessageThreading": {
                    "Status": "ENABLED",
                    "ReplyToLocalPartPrefix": "",
                    "ReplyRuleSetArn": arn,
                },
            })),
            refusal: None,
        },
        CreateCase {
            case: "an empty custom redirect domain states no domain at all",
            verified_domain: None,
            tracking_options: json!({
                "CustomRedirectDomain": "",
                "MessageThreading": {"Status": "ENABLED", "ReplyRuleSetArn": arn},
            }),
            reported: Some(json!({
                "MessageThreading": {"Status": "ENABLED", "ReplyRuleSetArn": arn},
            })),
            refusal: None,
        },
        CreateCase {
            case: "the tracking domain alone, with no threading options",
            verified_domain: Some("example.net"),
            tracking_options: json!({"CustomRedirectDomain": "track.example.net"}),
            reported: Some(json!({"CustomRedirectDomain": "track.example.net"})),
            refusal: None,
        },
        CreateCase {
            case: "tracking options that state nothing at all",
            verified_domain: None,
            tracking_options: json!({}),
            reported: None,
            refusal: Some(Refusal::Sentence(
                state::TRACKING_OPTIONS_STATE_NOTHING.to_string(),
            )),
        },
        CreateCase {
            case: "tracking options that state only the policy",
            verified_domain: None,
            tracking_options: json!({"HttpsPolicy": "OPTIONAL"}),
            reported: None,
            refusal: Some(Refusal::Sentence(
                state::TRACKING_OPTIONS_STATE_NOTHING.to_string(),
            )),
        },
        CreateCase {
            case: "threading options with no status",
            verified_domain: None,
            tracking_options: json!({
                "MessageThreading": {"ReplyRuleSetArn": arn, "ReplyToLocalPartPrefix": "support"},
            }),
            reported: None,
            refusal: Some(Refusal::Sentence(format!(
                "Status{}",
                state::MESSAGE_THREADING_MEMBER_REQUIRED
            ))),
        },
        CreateCase {
            case: "threading options with no reply rule set",
            verified_domain: None,
            tracking_options: json!({"MessageThreading": {"Status": "ENABLED"}}),
            reported: None,
            refusal: Some(Refusal::Sentence(format!(
                "ReplyRuleSetArn{}",
                state::MESSAGE_THREADING_MEMBER_REQUIRED
            ))),
        },
        CreateCase {
            case: "a threading status outside the value set",
            verified_domain: None,
            tracking_options: json!({
                "MessageThreading": {"Status": "enabled", "ReplyRuleSetArn": arn},
            }),
            reported: None,
            refusal: Some(Refusal::BoundaryReport(
                "trackingOptions.messageThreading.status",
            )),
        },
    ];
    // Both values of the status enum reach the store, read back as the create stated them.
    for status in FEATURE_STATUSES {
        rows.push(CreateCase {
            case: "each value of the threading status",
            verified_domain: None,
            tracking_options: json!({
                "MessageThreading": {"Status": status, "ReplyRuleSetArn": arn},
            }),
            reported: Some(json!({
                "MessageThreading": {"Status": status, "ReplyRuleSetArn": arn},
            })),
            refusal: None,
        });
    }
    rows
}

#[tokio::test]
async fn a_create_states_the_tracking_domain_the_threading_options_or_both() {
    for row in create_cases() {
        let case = row.case;
        let stated = row.tracking_options.clone();
        let ses = Ses::new();
        if let Some(domain) = row.verified_domain {
            ses.verify_identity(domain).await;
        }

        let name = "threaded_set";
        let created = ses
            .create_set(json!({
                "ConfigurationSetName": name,
                "TrackingOptions": row.tracking_options,
            }))
            .await;

        let Some(refusal) = row.refusal else {
            assert_eq!(
                created.status,
                200,
                "case {case:?} ({stated}): expected 200 from the create, got {} ({})",
                created.status,
                created.message()
            );
            let read = ses.get_set(name).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({stated}): expected 200 reading the set back, got {} ({})",
                read.status,
                read.message()
            );
            assert_eq!(
                read.member("TrackingOptions"),
                row.reported.unwrap_or(Value::Null),
                "case {case:?} ({stated}): unexpected TrackingOptions, got {:?}",
                read.member("TrackingOptions")
            );
            continue;
        };

        assert_refused(case, &stated, &created, &refusal);
        // A refused create persists nothing, so the name it asked for is still free.
        let read = ses.get_set(name).await;
        assert_eq!(
            (read.status, read.error_code().as_str()),
            (404, "NotFoundException"),
            "case {case:?} ({stated}): expected the refused create to store nothing, got {} ({})",
            read.status,
            read.message()
        );
    }
}

/// One row of the update table: the `TrackingOptions` the update states over a set that
/// already holds a tracking domain, a policy and threading options, and the object a read
/// of the set must report afterwards.
struct UpdateCase {
    case: &'static str,
    stated: Value,
    reported: Option<Value>,
    refusal: Option<Refusal>,
}

/// The tracking options every row of the update table starts from: a verified tracking
/// domain, a policy and complete threading options.
fn held_tracking_options() -> Value {
    json!({
        "CustomRedirectDomain": "track.example.com",
        "HttpsPolicy": "REQUIRE",
        "MessageThreading": {
            "Status": "DISABLED",
            "ReplyToLocalPartPrefix": "support",
            "ReplyToDisplayName": "Example Support",
            "ReplyRuleSetArn": default_rule_set_arn(),
        },
    })
}

/// The held options with the members of `changes` written over its `MessageThreading`.
fn held_with_threading(changes: Value) -> Value {
    let mut held = held_tracking_options();
    let threading = held["MessageThreading"].as_object_mut().expect("an object");
    for (member, value) in changes.as_object().expect("an object") {
        threading.insert(member.clone(), value.clone());
    }
    held
}

/// The rows of the update table.
fn update_cases() -> Vec<UpdateCase> {
    let moved_arn = rule_set_arn("us-west-2", "210987654321", "p7wz3mcvq9xrkh5tdnbl82gy");
    vec![
        UpdateCase {
            case: "only the status, which leaves every other member as it was",
            stated: json!({"MessageThreading": {"Status": "ENABLED"}}),
            reported: Some(held_with_threading(json!({"Status": "ENABLED"}))),
            refusal: None,
        },
        UpdateCase {
            case: "only the reply-to prefix",
            stated: json!({"MessageThreading": {"ReplyToLocalPartPrefix": "replies"}}),
            reported: Some(held_with_threading(
                json!({"ReplyToLocalPartPrefix": "replies"}),
            )),
            refusal: None,
        },
        UpdateCase {
            case: "an EMPTY reply-to prefix, which is a value and not an omission",
            stated: json!({"MessageThreading": {"ReplyToLocalPartPrefix": ""}}),
            reported: Some(held_with_threading(json!({"ReplyToLocalPartPrefix": ""}))),
            refusal: None,
        },
        UpdateCase {
            case: "the display name and the rule set together",
            stated: json!({
                "MessageThreading": {
                    "ReplyToDisplayName": "Example Replies",
                    "ReplyRuleSetArn": moved_arn,
                },
            }),
            reported: Some(held_with_threading(json!({
                "ReplyToDisplayName": "Example Replies",
                "ReplyRuleSetArn": moved_arn,
            }))),
            refusal: None,
        },
        UpdateCase {
            case: "threading options stating no member at all",
            stated: json!({"MessageThreading": {}}),
            reported: Some(held_tracking_options()),
            refusal: None,
        },
        UpdateCase {
            case: "a custom redirect domain, which this operation does not change",
            stated: json!({"CustomRedirectDomain": "moved.example.com"}),
            reported: Some(held_tracking_options()),
            refusal: None,
        },
        UpdateCase {
            case: "a policy, which this operation does not change either",
            stated: json!({"CustomRedirectDomain": "track.example.com", "HttpsPolicy": "OPTIONAL"}),
            reported: Some(held_tracking_options()),
            refusal: None,
        },
        UpdateCase {
            case: "tracking options that state nothing at all",
            stated: json!({}),
            reported: Some(held_tracking_options()),
            refusal: Some(Refusal::Sentence(
                state::TRACKING_OPTIONS_STATE_NOTHING.to_string(),
            )),
        },
        UpdateCase {
            case: "a threading status outside the value set",
            stated: json!({"MessageThreading": {"Status": "PAUSED"}}),
            reported: Some(held_tracking_options()),
            refusal: Some(Refusal::BoundaryReport(
                "trackingOptions.messageThreading.status",
            )),
        },
    ]
}

#[tokio::test]
async fn an_update_writes_the_threading_members_it_states_and_no_other() {
    for row in update_cases() {
        let case = row.case;
        let stated = row.stated.clone();
        let ses = Ses::new();
        ses.verify_identity("example.com").await;
        let name = "threaded_set";
        let created = ses
            .create_set(json!({
                "ConfigurationSetName": name,
                "TrackingOptions": held_tracking_options(),
            }))
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected 200 creating the set, got {} ({})",
            created.status,
            created.message()
        );

        let updated = update_set(
            &ses,
            json!({"ConfigurationSetName": name, "TrackingOptions": row.stated}),
        )
        .await;
        match &row.refusal {
            None => {
                assert_eq!(
                    updated.status,
                    200,
                    "case {case:?} ({stated}): expected 200 from the update, got {} ({})",
                    updated.status,
                    updated.message()
                );
                assert!(
                    updated.is_empty_body(),
                    "case {case:?} ({stated}): UpdateConfigurationSetResponse declares no \
                     members, got {:?}",
                    updated.member("TrackingOptions")
                );
            }
            Some(refusal) => assert_refused(case, &stated, &updated, refusal),
        }

        let read = ses.get_set(name).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?} ({stated}): expected 200 reading the set back, got {} ({})",
            read.status,
            read.message()
        );
        assert_eq!(
            read.member("TrackingOptions"),
            row.reported.unwrap_or(Value::Null),
            "case {case:?} ({stated}): unexpected TrackingOptions after the update, got {:?}",
            read.member("TrackingOptions")
        );
    }
}

#[tokio::test]
async fn an_update_threads_a_set_that_held_no_tracking_options() {
    // A set created without tracking options holds none, and `TrackingOptions` admits the
    // threading options on their own, so the update is what gives the set its first ones —
    // and it gives it no tracking domain, which only `PutConfigurationSetTrackingOptions`
    // writes.
    let case = "a set that held no tracking options at all";
    let arn = default_rule_set_arn();
    let ses = Ses::new();
    let name = "plain_set";
    let created = ses.create_set(json!({"ConfigurationSetName": name})).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 creating the set, got {} ({})",
        created.status,
        created.message()
    );
    let read = ses.get_set(name).await;
    assert_eq!(
        read.member("TrackingOptions"),
        Value::Null,
        "case {case:?}: expected the created set to hold no tracking options, got {:?}",
        read.member("TrackingOptions")
    );

    let updated = update_set(
        &ses,
        json!({
            "ConfigurationSetName": name,
            "TrackingOptions": {
                "MessageThreading": {"Status": "ENABLED", "ReplyRuleSetArn": arn},
            },
        }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case {case:?}: expected 200 from the update, got {} ({})",
        updated.status,
        updated.message()
    );

    let read = ses.get_set(name).await;
    assert_eq!(
        read.member("TrackingOptions"),
        json!({"MessageThreading": {"Status": "ENABLED", "ReplyRuleSetArn": arn}}),
        "case {case:?}: unexpected TrackingOptions after the update, got {:?}",
        read.member("TrackingOptions")
    );

    // A second update states one member, and the set keeps what the first one wrote.
    let updated = update_set(
        &ses,
        json!({
            "ConfigurationSetName": name,
            "TrackingOptions": {"MessageThreading": {"ReplyToDisplayName": "Example Replies"}},
        }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case {case:?}: expected 200 from the second update, got {} ({})",
        updated.status,
        updated.message()
    );
    let read = ses.get_set(name).await;
    assert_eq!(
        read.member("TrackingOptions"),
        json!({
            "MessageThreading": {
                "Status": "ENABLED",
                "ReplyToDisplayName": "Example Replies",
                "ReplyRuleSetArn": arn,
            },
        }),
        "case {case:?}: unexpected TrackingOptions after the second update, got {:?}",
        read.member("TrackingOptions")
    );
}

#[tokio::test]
async fn an_update_of_a_set_the_account_does_not_hold_is_refused() {
    // The update addresses a set, so a name the account holds no set under is the modelled
    // 404 whatever threading options the request states, and nothing is stored under it.
    let case = "threading options for a set that does not exist";
    let ses = Ses::new();
    let name = "absent_set";
    let updated = update_set(
        &ses,
        json!({
            "ConfigurationSetName": name,
            "TrackingOptions": {
                "MessageThreading": {
                    "Status": "ENABLED",
                    "ReplyRuleSetArn": default_rule_set_arn(),
                },
            },
        }),
    )
    .await;
    assert_eq!(
        (updated.status, updated.error_code().as_str()),
        (404, "NotFoundException"),
        "case {case:?}: expected 404 NotFoundException, got {} {:?} ({})",
        updated.status,
        updated.error_code(),
        updated.message()
    );
    assert_eq!(
        updated.message(),
        state::configuration_set_not_found(name),
        "case {case:?}: expected the refusal to name the absent set, got {:?}",
        updated.message()
    );
    let read = ses.get_set(name).await;
    assert_eq!(
        (read.status, read.error_code().as_str()),
        (404, "NotFoundException"),
        "case {case:?}: expected the refused update to store nothing, got {} ({})",
        read.status,
        read.message()
    );
}

#[tokio::test]
async fn a_rule_set_arn_outside_the_modelled_form_is_refused() {
    // `MessageThreading$ReplyRuleSetArn` carries a modelled pattern and length, so a value
    // outside them is refused as input and the set keeps the options it held. The rows span
    // the ways a value misses the form: another resource's ARN, no ARN at all, and a
    // rule-set ARN whose identifier is too short for the pattern's bound.
    let arn = default_rule_set_arn();
    for stated in [
        "arn:aws:ses:us-east-1:123456789012:identity/example.com",
        "rs-ha3fdq8xvt6kzrbnw9plj47m",
        "arn:aws:ses:us-east-1:123456789012:mailmanager-rule-set/rs-short",
    ] {
        let case = stated;
        let ses = Ses::new();
        let name = "threaded_set";
        let created = ses
            .create_set(json!({
                "ConfigurationSetName": name,
                "TrackingOptions": {
                    "MessageThreading": {"Status": "ENABLED", "ReplyRuleSetArn": arn},
                },
            }))
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected 200 creating the set, got {} ({})",
            created.status,
            created.message()
        );

        let updated = update_set(
            &ses,
            json!({
                "ConfigurationSetName": name,
                "TrackingOptions": {"MessageThreading": {"ReplyRuleSetArn": stated}},
            }),
        )
        .await;
        assert_eq!(
            (updated.status, updated.error_code().as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {} {:?} ({})",
            updated.status,
            updated.error_code(),
            updated.message()
        );
        let read = ses.get_set(name).await;
        assert_eq!(
            read.pointer("/TrackingOptions/MessageThreading/ReplyRuleSetArn"),
            Some(json!(arn)),
            "case {case:?}: expected the refused update to leave the rule set as it was, \
             got {:?}",
            read.member("TrackingOptions")
        );
    }
}
