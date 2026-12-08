// SPDX-License-Identifier: CC0-1.0

//! WHICH members a `ListChannelNamespaces` entry carries, against the per-namespace read of
//! the same namespace.
//!
//! RULE: a listing entry of a channel namespace is a SUMMARY — it carries the namespace's
//! identity alone (`apiId`, `name`, `channelNamespaceArn`, `created`, `lastModified`, `tags`)
//! and none of the members that say how the namespace behaves (`codeHandlers`,
//! `handlerConfigs`, `publishAuthModes`, `subscribeAuthModes`), which `GetChannelNamespace`
//! is what serves. Every member the entry does carry is the value the per-namespace read
//! answers for it, because both project the one stored namespace.
//!
//! The operation says so itself: it "returns only high level details for the channel
//! namespace. To retrieve code handlers, use GetChannelNamespace"
//! (`smithy_query(query="doc", shape="ListChannelNamespaces")`), and the
//! members withheld are the whole CONFIGURATION a create or an update writes, not the handler
//! code alone. It matters because a client that reads a member's presence to decide whether it
//! already holds a namespace's configuration — the list-then-get pattern — would otherwise
//! read an empty override out of a listing and either rewrite the namespace with no
//! authorization override or report a configuration drift that is not there.
//!
//! The rows span what the rule generalises over: which of the four configuration members the
//! namespace carries (none, each on its own, all of them), how long its handler code is (one
//! line and the published maximum), how many types an override names, whether a handler
//! integration is configured and in which behaviour, and whether the namespace carries tags.
//! The whole table is asserted on the single-page listing and again on every page of a walk
//! that cuts the same namespaces one per page, so the projection is the entry's own and not a
//! property of the page it came from.
//!
//! Every assertion goes through the router the production emulator mounts, so these exercise
//! routing, restJson1 (de)serialization, the handlers and the shared engine together.
//!
//! The harness (`call`, `router`, `Answer`) is the error-contract suite's; the Event-API and
//! namespace helpers are the channel-namespace suite's. The sibling suite
//! `crate::listing_entry_projections` asserts the same split for an `Api`'s own listing.

use serde_json::{json, Value};

use crate::channel_namespaces::{
    create_event_api, create_handler_data_source, create_namespace, get_namespace, handler_config,
    modes, AUTHENTICATION_TYPES,
};
use crate::error_contract::{call, router, Answer};

/// The members a listing entry carries: the namespace's identity and its tags.
///
/// Source: the `ChannelNamespace` shape's member list
/// (`smithy_query(query="shape", shape="ChannelNamespace")`) minus [`DETAIL_MEMBERS`].
const SUMMARY_MEMBERS: &[&str] = &[
    "apiId",
    "channelNamespaceArn",
    "created",
    "lastModified",
    "name",
    "tags",
];

/// The members only `GetChannelNamespace` serves: everything a create or an update configures
/// on the namespace.
const DETAIL_MEMBERS: &[&str] = &[
    "codeHandlers",
    "handlerConfigs",
    "publishAuthModes",
    "subscribeAuthModes",
];

/// `Code`'s published maximum length, the bound on `codeHandlers`
/// (`@length` 1..32768, `smithy_query(query="shape", shape="Code")`).
const CODE_MAX_LEN: usize = 32_768;

/// The data sources the rows' handler integrations name, created under the API that holds the
/// namespaces: an integration names "the unique name of the data source that has been
/// configured on the API" (`Integration$dataSourceName`).
const DATA_SOURCES: &[&str] = &["summary_orders", "summary_audit"];

/// One namespace of the table: what the create carries beyond its name.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The handler code the namespace holds, or `None` for one that holds none.
    code_handlers: Option<String>,
    /// The auth types each override names, or `None` for an override the create omits.
    publish: Option<Vec<&'static str>>,
    subscribe: Option<Vec<&'static str>>,
    /// The `handlerConfigs` the create carries, if any.
    handler_configs: Option<Value>,
    tags: Option<Value>,
}

impl Row {
    /// This row as a `CreateChannelNamespace` request body.
    fn body(&self) -> Value {
        let mut body = json!({"name": self.name});
        if let Some(code) = &self.code_handlers {
            body["codeHandlers"] = json!(code);
        }
        if let Some(publish) = &self.publish {
            body["publishAuthModes"] = modes(publish);
        }
        if let Some(subscribe) = &self.subscribe {
            body["subscribeAuthModes"] = modes(subscribe);
        }
        if let Some(configs) = &self.handler_configs {
            body["handlerConfigs"] = configs.clone();
        }
        if let Some(tags) = &self.tags {
            body["tags"] = tags.clone();
        }
        body
    }
}

/// The table, built here rather than as a `const` because one row carries code of the
/// published maximum length.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a namespace configuring nothing at all",
            name: "bare",
            code_handlers: None,
            publish: None,
            subscribe: None,
            handler_configs: None,
            tags: None,
        },
        Row {
            case: "a namespace carrying a one-line handler and nothing else",
            name: "code-only",
            code_handlers: Some("export function onPublish(ctx) { return ctx.events }".to_string()),
            publish: None,
            subscribe: None,
            handler_configs: None,
            tags: None,
        },
        Row {
            case: "a namespace overriding publishing on one type",
            name: "publish-override",
            code_handlers: None,
            publish: Some(vec!["API_KEY"]),
            subscribe: None,
            handler_configs: None,
            tags: None,
        },
        Row {
            case: "a namespace overriding subscribing on every modelled type, tagged",
            name: "subscribe-override",
            code_handlers: None,
            publish: None,
            subscribe: Some(AUTHENTICATION_TYPES.to_vec()),
            handler_configs: None,
            tags: Some(json!({"stage": "beta", "owner": "events"})),
        },
        Row {
            case: "a namespace configuring an onPublish integration only",
            name: "integration-only",
            code_handlers: None,
            publish: None,
            subscribe: None,
            handler_configs: Some(json!({
                "onPublish": handler_config("CODE", DATA_SOURCES[0], None),
            })),
            tags: None,
        },
        Row {
            case: "a namespace carrying code at the published maximum with both overrides, \
                   both integrations and tags",
            name: "fully-configured",
            code_handlers: Some(format!(
                "export const handler = () => null;{}",
                "/".repeat(CODE_MAX_LEN - "export const handler = () => null;".len())
            )),
            publish: Some(vec!["API_KEY", "AWS_IAM"]),
            subscribe: Some(vec!["AWS_LAMBDA"]),
            handler_configs: Some(json!({
                "onPublish": handler_config("DIRECT", DATA_SOURCES[0], Some("REQUEST_RESPONSE")),
                "onSubscribe": handler_config("CODE", DATA_SOURCES[1], None),
            })),
            tags: Some(json!({"stage": "prod"})),
        },
    ]
}

/// The entries one `ListChannelNamespaces` page carries, requiring the 200 the model binds to
/// the operation.
async fn page(
    router: &smithy_server_runtime::MultiServiceRouter,
    api_id: &str,
    query: &str,
) -> (Vec<Value>, Option<String>) {
    let listed: Answer = call(
        router,
        "GET",
        &format!("/v2/apis/{api_id}/channelNamespaces{query}"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case the listing of {api_id:?}{query}: expected ListChannelNamespaces 200, got {listed:?}"
    );
    let entries = listed.body["channelNamespaces"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    (
        entries,
        listed.body["nextToken"].as_str().map(str::to_string),
    )
}

/// The member names `entry` carries, in order.
fn members_of(entry: &Value) -> Vec<String> {
    entry
        .as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// Assert `entry` is the summary of the namespace `GetChannelNamespace` serves for `row`,
/// naming the case and the entry it came from.
fn assert_is_the_summary(case: &str, source: &str, entry: &Value, served: &Value) {
    let mut expected: Vec<String> = SUMMARY_MEMBERS.iter().map(|m| (*m).to_string()).collect();
    expected.sort();
    let mut carried = members_of(entry);
    carried.sort();
    assert_eq!(
        carried, expected,
        "case {case:?} ({source}): expected the summary members {expected:?}, got {carried:?} \
         in {entry}"
    );
    for member in DETAIL_MEMBERS {
        assert!(
            entry.get(member).is_none(),
            "case {case:?} ({source}): expected the entry to leave {member:?} to \
             GetChannelNamespace, got {entry}"
        );
    }
    for member in SUMMARY_MEMBERS {
        assert_eq!(
            &entry[member], &served[member],
            "case {case:?} ({source}): expected {member:?} to be the value the read answers \
             ({}), got {}",
            served[member], entry[member]
        );
    }
}

/// RULE: every `ListChannelNamespaces` entry carries the namespace's identity members alone,
/// withholds every member the per-namespace read serves, and agrees with that read about each
/// member it carries — whatever the namespace configures, and whichever page of the listing
/// the entry is cut into.
#[tokio::test]
async fn a_listed_channel_namespace_is_the_summary_of_the_read() {
    let router = router();
    let api_id = create_event_api(&router, "Events_summaries", AUTHENTICATION_TYPES).await;
    for data_source in DATA_SOURCES {
        create_handler_data_source(&router, &api_id, data_source).await;
    }

    let rows = rows();
    for row in &rows {
        let created = create_namespace(&router, &api_id, row.body()).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected CreateChannelNamespace 200, got {created:?}",
            row.case
        );
    }

    // The whole listing in one page, and the same namespaces cut one per page: the entry's
    // projection is its own, so neither walk reports a different member set.
    let (whole, resumed) = page(&router, &api_id, "").await;
    assert_eq!(
        whole.len(),
        rows.len(),
        "case the whole listing: expected one entry per namespace, got {whole:?}"
    );
    assert!(
        resumed.is_none(),
        "case the whole listing: a single page resumes from nothing, got {resumed:?}"
    );

    let mut paged: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=rows.len() {
        let query = match &token {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let (entries, next) = page(&router, &api_id, &query).await;
        assert!(
            entries.len() <= 1,
            "case paging one per page: expected at most one entry per page, got {entries:?}"
        );
        paged.extend(entries);
        token = next;
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        paged.len(),
        rows.len(),
        "case paging one per page: expected every namespace across the walk, got {paged:?}"
    );

    for row in &rows {
        let read = get_namespace(&router, &api_id, row.name).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected GetChannelNamespace 200, got {read:?}",
            row.case
        );
        let served = read.body["channelNamespace"].clone();

        // The read serves every member the listing holds back, so the rule is about WHICH
        // call carries them rather than about a member nobody has.
        for member in DETAIL_MEMBERS {
            if *member == "codeHandlers" && row.code_handlers.is_none() {
                // The namespace holds no code at all, so neither call reports any.
                continue;
            }
            assert!(
                !served[member].is_null(),
                "case {:?}: expected GetChannelNamespace to serve {member:?}, got {served}",
                row.case
            );
        }
        assert_eq!(
            served["codeHandlers"].as_str(),
            row.code_handlers.as_deref(),
            "case {:?}: expected the read to serve the namespace's own code, got {read:?}",
            row.case
        );

        for (source, entries) in [("the whole listing", &whole), ("the paged walk", &paged)] {
            let entry = entries
                .iter()
                .find(|entry| entry["name"] == json!(row.name))
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?} ({source}): expected an entry for the namespace, got {entries:?}",
                        row.case
                    )
                });
            assert_is_the_summary(row.case, source, &entry, &served);
        }
    }
}
