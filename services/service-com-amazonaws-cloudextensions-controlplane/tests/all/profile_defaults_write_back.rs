// SPDX-License-Identifier: CC0-1.0

//! The `extensionDefaults` a profile read REPORTS are the defaults in FORCE, computed from
//! the stored profile rather than echoed from the request that created it — so the reported
//! value is complete and writable.
//!
//! The rules under test:
//!
//! * every read of a profile carries `extensionDefaults`, down to
//!   `interfaceDefaults.http.authentication`, whatever the create submitted and however the
//!   profile is addressed (by id or by name) — a structure with no set member inside it is a
//!   present value serialized as `{}`, never an absent member;
//! * writing the reported value straight back changes nothing a read reports: an
//!   edit-then-write round trip over a read is IDEMPOTENT, which is only true if the read
//!   reports the defaults in force rather than the `Option` the create stored;
//! * a default the profile acquires through an update is reported the same way, and the
//!   service's default is back in force for a default an update removes;
//! * the defaults a profile reports are the ones its entries report inheriting, before and
//!   after such a write-back.
//!
//! The existing suites assert what each answer reports for a given create; this one asserts
//! the invariant over the read value itself. Each case drives its own emulator, so no case
//! depends on another's writes.

use serde_json::{json, Value};

use crate::harness::{call, create_entry, emulator, id_of, PARAMETERS_EXTENSION};

/// A role ARN the model's `ClearableRoleArn` admits
/// (`^$|^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$`).
const ROLE: &str = "arn:aws:iam::000000000000:role/written-back";

/// The HTTP authentication in force where nothing names one: the `runtimeCredentials`
/// member of the `Authentication` union, whose target declares no member, so it carries `{}`.
fn runtime_credentials() -> Value {
    json!({ "runtimeCredentials": {} })
}

/// The `authentication` a body reports under `extensionDefaults.interfaceDefaults.http`, or
/// `Value::Null` when any step of that path is missing.
fn reported_authentication(body: &Value) -> Value {
    body.get("extensionDefaults")
        .and_then(|defaults| defaults.get("interfaceDefaults"))
        .and_then(|interfaces| interfaces.get("http"))
        .and_then(|http| http.get("authentication"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// One row: the `extensionDefaults` a create submits (`Value::Null` for a create that omits
/// the member), and the `authentication` every later read must report in force.
struct WriteBackCase {
    case: &'static str,
    submitted: Value,
    authentication: Value,
}

#[tokio::test]
async fn the_defaults_a_read_reports_write_back_unchanged() {
    for (row, WriteBackCase {
        case,
        submitted,
        authentication,
    }) in [
        WriteBackCase {
            case: "a create that submits no defaults at all",
            submitted: Value::Null,
            authentication: runtime_credentials(),
        },
        WriteBackCase {
            case: "an empty defaults structure",
            submitted: json!({}),
            authentication: runtime_credentials(),
        },
        WriteBackCase {
            case: "an empty http structure",
            submitted: json!({ "interfaceDefaults": { "http": {} } }),
            authentication: runtime_credentials(),
        },
        WriteBackCase {
            case: "a default role only",
            submitted: json!({ "executionRole": ROLE }),
            authentication: runtime_credentials(),
        },
        WriteBackCase {
            case: "an http authentication of none",
            submitted: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
            authentication: json!({ "none": true }),
        },
        WriteBackCase {
            case: "a default role and an issued extension key",
            submitted: json!({
                "executionRole": ROLE,
                "interfaceDefaults": {
                    "http": {
                        "authentication": {
                            "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
                        },
                    },
                },
            }),
            authentication: json!({
                "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
            }),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let name = format!("write-back-case-{row:02}");
        let mut request = json!({ "name": name });
        if !submitted.is_null() {
            request["extensionDefaults"] = submitted;
        }
        let (status, created) = call(&router, "POST", "/profiles", Some(&request)).await;
        assert_eq!(status, 201, "case {case:?}: create answered {created}");
        let id = id_of(&created);

        // What the profile reports is the same whichever identifier addresses it, and it
        // always reaches the http authentication in force.
        let (status, read) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read by id answered {read}");
        assert_eq!(
            reported_authentication(&read),
            authentication,
            "case {case:?}: a read by id must report authentication {authentication}, \
             got {read}"
        );
        let (status, by_name) = call(&router, "GET", &format!("/profiles/{name}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read by name answered {by_name}");
        assert_eq!(
            by_name["extensionDefaults"], read["extensionDefaults"],
            "case {case:?}: a read by name must report the defaults a read by id does, \
             got {by_name}"
        );

        // The reported value written straight back leaves the report identical: the read is
        // a projection of the defaults in force, so it is a value a caller can edit and
        // store without losing any of them.
        let reported = read["extensionDefaults"].clone();
        let (status, rewritten) = call(
            &router,
            "PATCH",
            &format!("/profiles/{id}"),
            Some(&json!({ "extensionDefaults": reported })),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: write-back answered {rewritten}");
        assert_eq!(
            rewritten["extensionDefaults"], read["extensionDefaults"],
            "case {case:?}: writing {} back must report it unchanged, got {rewritten}",
            read["extensionDefaults"]
        );
        let (status, after) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read after write-back: {after}");
        assert_eq!(
            after["extensionDefaults"], read["extensionDefaults"],
            "case {case:?}: a read after the write-back must report {}, got {after}",
            read["extensionDefaults"]
        );

        // One tree, read through two members: what the profile reports is what its entries
        // inherit.
        let (status, entry) = create_entry(&router, &name, PARAMETERS_EXTENSION, json!({})).await;
        assert_eq!(status, 201, "case {case:?}: create entry answered {entry}");
        assert_eq!(
            entry["inherited"], after["extensionDefaults"],
            "case {case:?}: an entry must inherit the defaults the profile reports, \
             got {entry}"
        );
    }
}

/// A profile created with no defaults reports the service's own; a default it acquires by
/// update is reported in place of that, and removing the default role leaves the service's
/// http authentication in force — the read follows the STATE, not the create request.
#[tokio::test]
async fn an_update_moves_which_defaults_a_read_reports() {
    let router = emulator();
    let (status, created) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "acquires-defaults" })),
    )
    .await;
    assert_eq!(status, 201, "create answered {created}");
    let id = id_of(&created);
    assert_eq!(
        created["extensionDefaults"],
        json!({ "interfaceDefaults": { "http": { "authentication": runtime_credentials() } } }),
        "case \"created with none\": the service's defaults are in force, got {created}"
    );

    // Each step: the patch applied, and the whole `extensionDefaults` every read must
    // report afterwards.
    let steps = [
        (
            "an update that sets a default role",
            json!({ "extensionDefaults": { "executionRole": ROLE } }),
            json!({
                "executionRole": ROLE,
                "interfaceDefaults": { "http": { "authentication": runtime_credentials() } },
            }),
        ),
        (
            "an update that sets an http authentication of none",
            json!({
                "extensionDefaults": {
                    "interfaceDefaults": { "http": { "authentication": { "none": true } } },
                },
            }),
            json!({
                "executionRole": ROLE,
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
        ),
        (
            // "On update, an empty string removes the default role."
            "an update that removes the default role",
            json!({ "extensionDefaults": { "executionRole": "" } }),
            json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
        ),
        (
            "an update that restores the service's own http authentication",
            json!({
                "extensionDefaults": {
                    "interfaceDefaults": { "http": { "authentication": runtime_credentials() } },
                },
            }),
            json!({
                "interfaceDefaults": { "http": { "authentication": runtime_credentials() } },
            }),
        ),
    ];

    for (case, patch, reported) in steps {
        let (status, updated) =
            call(&router, "PATCH", &format!("/profiles/{id}"), Some(&patch)).await;
        assert_eq!(status, 200, "case {case:?}: update answered {updated}");
        assert_eq!(
            updated["extensionDefaults"], reported,
            "case {case:?}: the update must report {reported}, got {updated}"
        );
        let (status, read) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read answered {read}");
        assert_eq!(
            read["extensionDefaults"], reported,
            "case {case:?}: a read must report {reported}, got {read}"
        );
    }
}
