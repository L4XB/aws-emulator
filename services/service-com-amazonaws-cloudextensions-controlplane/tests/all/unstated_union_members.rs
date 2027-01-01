// SPDX-License-Identifier: CC0-1.0

//! A union-typed member a request carries with NO member set — the choice it does not make.
//!
//! The rules under test:
//!
//! * a union is a CHOICE among its members, so a body carrying one with no member inside it
//!   (`{}`, or the `null` that states nothing either) makes no choice and carries NO VALUE for
//!   that member: the request is served rather than refused, at every operation of this
//!   service whose input reaches a union;
//! * the defaults a request carries for one interface type are the defaults the profile then
//!   holds for that type, so an update carrying the http defaults with no authentication
//!   chosen inside them removes the authentication the profile held — and every read of it
//!   then reports the service's own, the Cloud Extensions Runtime's credentials;
//! * a type the request does NOT carry keeps the defaults the profile holds for it, and so
//!   does every other default beside it;
//! * the per-interface options an entry write carries are the options the entry then holds, so
//!   an authentication chosen with no member inside them leaves the entry with none of its own.
//!
//! A union carrying MORE THAN ONE member — and one carrying none as the ENTRY of a map, whose
//! key the request states as well — is the other half of the arity rule and is refused:
//! `request_validation_envelope` asserts that. Each case drives its own emulator, so no case
//! depends on another's writes.

use serde_json::{json, Value};

use crate::harness::{call, create_entry, create_profile, emulator, id_of, SECRETS_EXTENSION};

/// A role ARN the model's `ClearableRoleArn` admits
/// (`^$|^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$`), held as a
/// default beside the authentication so a case shows what a write leaves alone.
const ROLE: &str = "arn:aws:iam::000000000000:role/chooses-nothing";

/// The interface every release of [`SECRETS_EXTENSION`] declares ("The interfaces this
/// extension serves to clients", from the published `GetExtension` configuration).
const INTERFACE: &str = "httpApi";

/// The HTTP authentication the service itself puts in force where a profile names none: the
/// `runtimeCredentials` member of the `Authentication` union, whose `RuntimeCredentials`
/// target declares no member at all, so it carries `{}`.
fn runtime_credentials() -> Value {
    json!({ "runtimeCredentials": {} })
}

/// An issued extension key, the authentication a profile holds in one of the cases below.
fn extension_key() -> Value {
    json!({ "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" } })
}

/// The whole `extensionDefaults` a profile holding `authentication` beside [`ROLE`] reports.
fn defaults_holding(authentication: &Value) -> Value {
    json!({
        "executionRole": ROLE,
        "interfaceDefaults": { "http": { "authentication": authentication } },
    })
}

/// The `authentication` a profile body reports under `extensionDefaults.interfaceDefaults.http`,
/// or `Value::Null` when any step of that path is missing.
fn reported_authentication(body: &Value) -> Value {
    body.get("extensionDefaults")
        .and_then(|defaults| defaults.get("interfaceDefaults"))
        .and_then(|interfaces| interfaces.get("http"))
        .and_then(|http| http.get("authentication"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `authentication` an entry body reports for [`INTERFACE`], or `Value::Null` when it
/// reports none for it.
fn entry_authentication(body: &Value) -> Value {
    body.get("interfaces")
        .and_then(|interfaces| interfaces.get(INTERFACE))
        .and_then(|options| options.get("http"))
        .and_then(|http| http.get("authentication"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: a create whose authentication union carries no member makes no choice, so the profile
/// it creates holds no authentication of its own and every read of it reports the service's
/// own.
///
/// The rows span what the rule generalises over: the two ways a body states nothing (an empty
/// object and `null`), how much of the path above the union the body carries, and a body that
/// does choose a member.
#[tokio::test]
async fn a_create_that_chooses_no_authentication_reports_the_services_own() {
    // (case, the `interfaceDefaults` the create submits, the authentication every read
    // reports)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "the authentication union carried with no member",
            json!({ "http": { "authentication": {} } }),
            runtime_credentials(),
        ),
        (
            "the authentication union stated as null",
            json!({ "http": { "authentication": null } }),
            runtime_credentials(),
        ),
        (
            "the http defaults above it carried empty",
            json!({ "http": {} }),
            runtime_credentials(),
        ),
        (
            "the interface defaults above those carried empty",
            json!({}),
            runtime_credentials(),
        ),
        (
            "a union that does choose a member",
            json!({ "http": { "authentication": { "none": true } } }),
            json!({ "none": true }),
        ),
    ];

    for (row, (case, submitted, reported)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("chooses-nothing-{row:02}");
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&json!({
                "name": name,
                "extensionDefaults": {
                    "executionRole": ROLE,
                    "interfaceDefaults": submitted,
                },
            })),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create answered {status} {created}");
        assert_eq!(
            created["extensionDefaults"],
            defaults_holding(&reported),
            "case {case:?}: the create must report {}, got {created}",
            defaults_holding(&reported)
        );

        // Read back through the implemented reader: the answer is the stored record's, not
        // the request's echo.
        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{}", id_of(&created)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read answered {status} {read}");
        assert_eq!(
            read["extensionDefaults"],
            defaults_holding(&reported),
            "case {case:?}: a read must report {}, got {read}",
            defaults_holding(&reported)
        );
    }
}

/// One update over a profile that already holds an authentication.
struct ResetCase {
    case: &'static str,
    /// The authentication the profile holds before the update.
    stored: Value,
    /// The whole body the update carries.
    patch: Value,
    /// The authentication every read must report afterwards.
    reported: Value,
}

/// RULE: the defaults an update carries for one interface type are the defaults the profile
/// then holds for that type — so an authentication union carried with no member removes the
/// one the profile held, and its reads report the service's own — while a type the update does
/// not carry, and every default beside it, is left exactly as it was.
///
/// The rows span what the rule generalises over: the two ways a body states no member, which
/// authentication the profile held, how much of the path the update carries (the union, the
/// http defaults, the interface defaults, nothing at all) and an update that does choose a
/// member.
#[tokio::test]
async fn an_update_that_chooses_no_authentication_removes_the_one_the_profile_held() {
    let rows = [
        ResetCase {
            case: "the authentication union carried with no member",
            stored: json!({ "none": true }),
            patch: json!({
                "extensionDefaults": {
                    "interfaceDefaults": { "http": { "authentication": {} } },
                },
            }),
            reported: runtime_credentials(),
        },
        ResetCase {
            case: "the authentication union stated as null, over an issued key",
            stored: extension_key(),
            patch: json!({
                "extensionDefaults": {
                    "interfaceDefaults": { "http": { "authentication": null } },
                },
            }),
            reported: runtime_credentials(),
        },
        ResetCase {
            case: "the http defaults carried empty, which choose no authentication either",
            stored: json!({ "none": true }),
            patch: json!({ "extensionDefaults": { "interfaceDefaults": { "http": {} } } }),
            reported: runtime_credentials(),
        },
        ResetCase {
            case: "an update that does choose a member",
            stored: json!({ "none": true }),
            patch: json!({
                "extensionDefaults": {
                    "interfaceDefaults": {
                        "http": { "authentication": { "runtimeCredentials": {} } },
                    },
                },
            }),
            reported: runtime_credentials(),
        },
        ResetCase {
            case: "interface defaults that name no interface type, so the http type is kept",
            stored: json!({ "none": true }),
            patch: json!({ "extensionDefaults": { "interfaceDefaults": {} } }),
            reported: json!({ "none": true }),
        },
        ResetCase {
            case: "an update that carries no defaults at all",
            stored: extension_key(),
            patch: json!({ "description": "the defaults this update does not carry" }),
            reported: extension_key(),
        },
    ];

    for (
        row,
        ResetCase {
            case,
            stored,
            patch,
            reported,
        },
    ) in rows.into_iter().enumerate()
    {
        let router = emulator();
        let name = format!("authentication-reset-{row:02}");
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&json!({
                "name": name,
                "extensionDefaults": {
                    "executionRole": ROLE,
                    "interfaceDefaults": { "http": { "authentication": stored } },
                },
            })),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create answered {status} {created}");
        assert_eq!(
            reported_authentication(&created),
            stored,
            "case {case:?}: the profile must start out holding {stored}, got {created}"
        );

        let (status, updated) = call(&router, "PATCH", &format!("/profiles/{name}"), Some(&patch))
            .await;
        assert_eq!(status, 200, "case {case:?}: update answered {status} {updated}");
        assert_eq!(
            updated["extensionDefaults"],
            defaults_holding(&reported),
            "case {case:?}: the update must report {}, got {updated}",
            defaults_holding(&reported)
        );

        // The write, read back: the defaults the update left are the ones the profile holds.
        let (status, read) = call(&router, "GET", &format!("/profiles/{name}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read answered {status} {read}");
        assert_eq!(
            read["extensionDefaults"],
            defaults_holding(&reported),
            "case {case:?}: a read must report {}, got {read}",
            defaults_holding(&reported)
        );
    }
}

/// RULE: the per-interface options an entry write carries are the options the entry then
/// holds, and an authentication chosen with no member inside them carries none — so the entry
/// holds no authentication of its own for that interface, while the base path the service
/// assigns is reported whatever the request configured.
///
/// The rows span what the rule generalises over: the two ways a body states no member, and
/// options that do choose one. An interface whose OPTIONS carry no member is the other half of
/// the arity rule, refused because the request states that interface's id as well —
/// `request_validation_envelope` asserts that.
#[tokio::test]
async fn an_entry_write_that_chooses_no_interface_authentication_holds_none() {
    // (case, the `interfaces` the write carries, the authentication the entry then reports)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "the authentication inside the options carried with no member",
            json!({ INTERFACE: { "http": { "authentication": {} } } }),
            Value::Null,
        ),
        (
            "that authentication stated as null",
            json!({ INTERFACE: { "http": { "authentication": null } } }),
            Value::Null,
        ),
        (
            "options that do choose a member",
            json!({ INTERFACE: { "http": { "authentication": { "none": true } } } }),
            json!({ "none": true }),
        ),
    ];

    for (row, (case, carried, reported)) in rows.into_iter().enumerate() {
        let router = emulator();
        let created_in = format!("entry-created-{row:02}");
        let patched_in = format!("entry-patched-{row:02}");
        create_profile(&router, &created_in).await;
        create_profile(&router, &patched_in).await;

        // A create that carries the options.
        let (status, created) = create_entry(
            &router,
            &created_in,
            SECRETS_EXTENSION,
            json!({ "name": "created-entry", "interfaces": carried.clone() }),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create answered {status} {created}");
        assert_eq!(
            entry_authentication(&created),
            reported,
            "case {case:?}: the created entry must report authentication {reported}, \
             got {created}"
        );
        // "Set by the service; a request that sets it is rejected": the interface is served
        // under the extension's own name whatever the entry configured for it.
        assert_eq!(
            created["interfaces"][INTERFACE]["http"]["basePath"],
            json!("secretsmanager"),
            "case {case:?}: the service assigns the base path, got {created}"
        );

        // And an update of an entry that held an authentication of its own, which the options
        // the update carries replace.
        let (status, holding) = create_entry(
            &router,
            &patched_in,
            SECRETS_EXTENSION,
            json!({
                "name": "patched-entry",
                "interfaces": { INTERFACE: { "http": { "authentication": { "none": true } } } },
            }),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create answered {status} {holding}");
        assert_eq!(
            entry_authentication(&holding),
            json!({ "none": true }),
            "case {case:?}: the entry must start out holding its own authentication, \
             got {holding}"
        );
        let entry = format!("/profiles/{patched_in}/entries/{}", id_of(&holding));
        let (status, updated) = call(
            &router,
            "PATCH",
            &entry,
            Some(&json!({ "interfaces": carried })),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: update answered {status} {updated}");
        assert_eq!(
            entry_authentication(&updated),
            reported,
            "case {case:?}: the updated entry must report authentication {reported}, \
             got {updated}"
        );

        // The write, read back through the implemented reader.
        let (status, read) = call(&router, "GET", &entry, None).await;
        assert_eq!(status, 200, "case {case:?}: read answered {status} {read}");
        assert_eq!(
            entry_authentication(&read),
            reported,
            "case {case:?}: a read must report authentication {reported}, got {read}"
        );
    }
}
