// SPDX-License-Identifier: CC0-1.0

//! The WATCH half of a cluster's Kubernetes API: the request a client makes to be TOLD
//! about a collection's changes, and the stream of events it reads on that connection.
//!
//! # The rule this module implements
//!
//! A Kubernetes client does not poll: it LISTS a collection and then WATCHES it. "Watch
//! for changes to the described resources and return them as a stream of add, update, and
//! remove notifications" is what `watch=true` asks for, and the answer is not a document
//! but a STREAM that stays open — one `WatchEvent` per change, each naming the `type` of
//! change (`ADDED`, `MODIFIED`, `DELETED`) and carrying the `object` as it now stands.
//! Everything a client builds on that stream depends on it: a rollout a client waits for,
//! a condition it waits on, a controller that reacts to a change. A request answered with
//! a plain list instead is a stream the client cannot read, so it re-establishes the watch
//! and waits for ever — the one failure mode worse than an error.
//!
//! What the events report is what a LIST of the same collection reports: the stream is the
//! same answer, delivered as it changes. So the watch is served by serving that request
//! again — with the selectors, the namespace and the identity it was made with
//! ([`super::kubernetes_api::serve`]) — and comparing the objects with the ones already
//! sent: an object that was not there is `ADDED`, one whose document differs is `MODIFIED`,
//! and one that is gone is `DELETED`, carrying the object as it last stood. A client
//! therefore cannot read anything off a watch that a read of the collection would not
//! report, and the stream reports a change the CLUSTER made — a pod its node started, a
//! replica count its controller reconciled — rather than only one a caller asked for.
//!
//! A watch the client asked to resume `resourceVersion` from is told about what changes
//! AFTER it rather than about what is already there, which is what a client that has just
//! listed the collection asks for; one that names no revision reads the collection's
//! current objects as `ADDED` first, as a watch opened without one does.
//!
//! # The collection ITSELF on the stream
//!
//! A client may ask for the collection on the stream rather than listing it first:
//! `sendInitialEvents` asks the server to send "the objects that are currently in the
//! collection" as `ADDED` events "followed by a `BOOKMARK` event", and that bookmark
//! "will have the `k8s.io/initial-events-end` annotation set to true". The bookmark is
//! the WHOLE of what tells such a client that the state it is building its cache from is
//! complete: a stream that sends the objects and no bookmark leaves it waiting for a
//! signal that never comes, so every command built on that cache — a rollout a client
//! waits for, a condition it waits on — hangs rather than ending. So the first look of
//! such a watch reports what is there and is followed by that bookmark, carrying the
//! revision the collection was read at ([`super::kubernetes_lists`]) and no change at all.
//!
//! # What is real here
//!
//! Nothing is invented and nothing is retained: every event carries a document this
//! server would answer a read with at that instant, and a collection that does not change
//! produces no events. The stream is held open for the window the client asked for
//! ([`WATCH_TIMEOUT_CEILING`]), then CLOSED cleanly — which is what the API server does
//! with a watch whose timeout passed, and what a client answers by listing and watching
//! again.
//!
//! The connection carries no task of its own: the stream is the response BODY, so it is
//! driven by the HTTP server polling it, it holds no store of this service between
//! events, and a client that goes away drops it. Each wake-up also drives the clock of
//! the cluster's pods exactly as a request does
//! ([`super::kubernetes_api::drive_pod_clock`]), because the moves that clock owes are
//! owed whether the client polls or watches.

use ::std::collections::BTreeMap;
use ::std::convert::Infallible;
use ::std::future::Future as _;
use ::std::hash::{DefaultHasher, Hash as _, Hasher as _};
use ::std::pin::Pin;
use ::std::task::{Context, Poll};

use ::bytes::Bytes;
use ::hyper::body::Frame;

use super::kubernetes_authentication::TokenVerdict;
use super::kubernetes_api::{drive_pod_clock, serve, ApiRequest};
use super::pod_identity_plane::AuthPlane;
use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;

/// The query parameter that asks for the stream rather than for a document.
const WATCH_PARAMETER: &str = "watch";

/// The parameter a client resumes a watch from, and the one it states how long the server
/// is to hold the stream open with.
const RESOURCE_VERSION_PARAMETER: &str = "resourceVersion";
const TIMEOUT_PARAMETER: &str = "timeoutSeconds";

/// The parameter a client asks for the COLLECTION ITSELF to be sent on the stream with,
/// rather than reading it off a list first: `sendInitialEvents` asks the server to "send
/// the objects that are currently in the collection" as `ADDED` events "followed by a
/// `BOOKMARK` event". A client that asks for it builds its cache from the stream alone, so
/// that bookmark is the one signal it reads the end of the initial state off.
const SEND_INITIAL_EVENTS_PARAMETER: &str = "sendInitialEvents";

/// The `type` of each event: the three changes a watch reports, and the BOOKMARK with
/// which it reports its own PROGRESS — an event carrying no change at all, only the
/// revision the stream has reached.
const EVENT_ADDED: &str = "ADDED";
const EVENT_MODIFIED: &str = "MODIFIED";
const EVENT_DELETED: &str = "DELETED";
const EVENT_BOOKMARK: &str = "BOOKMARK";

/// The annotation the bookmark ENDING the initial state carries: that bookmark "will have
/// the `k8s.io/initial-events-end` annotation set to true", and a client reads the end of
/// the state it is building its cache from off exactly that annotation.
const INITIAL_EVENTS_END_ANNOTATION: &str = "k8s.io/initial-events-end";

/// How long the server holds ONE watch open at most, whatever the client asked for.
///
/// EMULATOR ceiling, under the rule every bound of this service's data plane follows: the
/// stream is held open by a client, so how long one of them can hold a connection of this
/// process is stated here. A watch that reaches it is CLOSED cleanly, which is how the API
/// server ends a watch whose timeout passed — a client answers that by listing and
/// watching again, so nothing of the collection is lost to it.
pub const WATCH_TIMEOUT_CEILING: ::std::time::Duration = ::std::time::Duration::from_secs(300);

/// How long the stream waits between looking at the collection again.
///
/// CHOSEN: a change the cluster's own controllers make is owed at an instant no client
/// calls at, so the stream has to look for itself; this is far shorter than any wait a
/// client puts on a rollout and long enough that holding a watch open costs no spin.
const WATCH_POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(200);

/// How many objects ONE watch keeps track of.
///
/// EMULATOR ceiling: the stream remembers what it has already sent so it can report what
/// CHANGED, and the collection is a caller's, so what one watch holds is bounded here. It
/// is above the objects one list answer of this server carries
/// ([`super::kubernetes_lists::MAX_LIST_RESPONSE_BYTES`] bounds that answer's bytes).
const MAX_WATCHED_OBJECTS: usize = 1_024;

/// Whether `query` asks for the STREAM: `watch=true` (or the `1` a client may write it
/// as), which is what turns a read of a collection into a watch of it.
#[must_use]
pub fn asked_for_stream(query: Option<&str>) -> bool {
    parameters(query).any(|(name, value)| {
        name == WATCH_PARAMETER && (value == "true" || value == "1")
    })
}

/// The `(name, value)` pairs `query` carries.
fn parameters(query: Option<&str>) -> impl Iterator<Item = (&str, &str)> {
    query
        .unwrap_or_default()
        .split('&')
        .filter_map(|parameter| parameter.split_once('='))
}

/// The value of the parameter `named`, where the query carries one.
fn parameter<'query>(query: Option<&'query str>, named: &str) -> Option<&'query str> {
    parameters(query)
        .find(|(name, _)| *name == named)
        .map(|(_, value)| value)
}

/// ONE watch request, as everything deciding it needs — the same request, kept so it can
/// be SERVED again every time the stream looks at the collection again.
///
/// Owned rather than borrowed: the request itself is gone by the time the stream is
/// polled, so what is carried is a copy of what [`ApiRequest`] is built from.
#[derive(Debug, Clone)]
pub struct WatchedRequest {
    method: String,
    path: String,
    query: Option<String>,
    authorization: Option<String>,
    cluster_id: Option<String>,
    user_agent: Option<String>,
    accept: Option<String>,
    impersonate_user: Option<String>,
    impersonate_groups: Vec<String>,
    content_type: String,
    token_verdict: TokenVerdict,
    /// Whether the ID token the request presented is one an identity provider the cluster
    /// trusts signed, established when the watch was opened
    /// ([`super::kubernetes_oidc_identity`]): the stream serves the same request again, so
    /// it is served as the identity that request authenticated.
    oidc_token_signed: bool,
}

impl WatchedRequest {
    /// The request `request` is, kept for the stream that serves it again.
    #[must_use]
    pub fn of(request: &ApiRequest<'_>) -> Self {
        Self {
            method: request.method.to_string(),
            path: request.path.to_string(),
            query: request.query.map(str::to_string),
            authorization: request.authorization.map(str::to_string),
            cluster_id: request.cluster_id.map(str::to_string),
            user_agent: request.user_agent.map(str::to_string),
            accept: request.accept.map(str::to_string),
            impersonate_user: request.impersonate_user.map(str::to_string),
            impersonate_groups: request
                .impersonate_groups
                .iter()
                .map(|group| (*group).to_string())
                .collect(),
            content_type: request.content_type.to_string(),
            token_verdict: request.token_verdict,
            oidc_token_signed: request.oidc_token_signed,
        }
    }

    /// Whether the client asked for the COLLECTION ITSELF on the stream
    /// ([`SEND_INITIAL_EVENTS_PARAMETER`]): such a watch reports what is already there
    /// whatever revision it was opened at, and the bookmark that ends that state is
    /// written after it.
    #[must_use]
    fn sends_initial_events(&self) -> bool {
        parameter(self.query.as_deref(), SEND_INITIAL_EVENTS_PARAMETER)
            .is_some_and(|value| value == "true" || value == "1")
    }

    /// The revision the client asked to resume the watch FROM, and `None` for a request
    /// that named none or named the one that asks for the collection as it stands
    /// ("resourceVersion=0").
    #[must_use]
    fn resumed_from(&self) -> Option<u64> {
        parameter(self.query.as_deref(), RESOURCE_VERSION_PARAMETER)?
            .parse::<u64>()
            .ok()
            .filter(|version| *version > 0)
    }

    /// How long the server holds this watch open: the window the client asked for
    /// ("timeoutSeconds: timeout for the list/watch call"), held to the ceiling this
    /// server holds one open for ([`WATCH_TIMEOUT_CEILING`]).
    #[must_use]
    fn held_open_for(&self) -> ::std::time::Duration {
        parameter(self.query.as_deref(), TIMEOUT_PARAMETER)
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|seconds| *seconds > 0)
            .map_or(WATCH_TIMEOUT_CEILING, |seconds| {
                ::std::time::Duration::from_secs(seconds).min(WATCH_TIMEOUT_CEILING)
            })
    }
}

/// The stream of events ONE watch reads: the collection it watches, the objects it has
/// already reported, and when it closes.
pub struct WatchStream {
    state: ::engine::ServiceState<ServiceStore>,
    auth: Option<AuthPlane>,
    key: (String, String),
    watched: WatchedRequest,
    /// What has already been REPORTED, which is what the next look is compared with.
    reported: ReportedObjects,
    /// Whether this client asked for the collection itself on the stream, which is what
    /// the bookmark ending the initial state is owed to
    /// ([`WatchedRequest::sends_initial_events`]).
    sends_initial_events: bool,
    /// The wait between looks, and when the stream closes.
    next_look: Pin<Box<::tokio::time::Sleep>>,
    closes_at: ::tokio::time::Instant,
}

/// The objects a watch has already REPORTED, and what each one stood as when it did.
///
/// Held apart from the stream because it is the whole of what decides an event: a look at
/// the collection produces events by comparing it with these, and nothing else.
#[derive(Debug, Default)]
pub struct ReportedObjects {
    /// The document each reported object last stood as, by the key that identifies it —
    /// the document is what a `DELETED` event carries.
    held: BTreeMap<String, (u64, ::serde_json::Value)>,
    /// Whether the collection has been looked at at all yet.
    opened: bool,
    /// Whether the FIRST look reports what is already there: a client that resumed from a
    /// revision asked about what changes after it, so what is there is taken as reported
    /// without an event.
    reports_what_is_there: bool,
}

impl ReportedObjects {
    /// Nothing reported yet, for a watch that reports what is already there or not
    /// ([`Self::reports_what_is_there`]).
    #[must_use]
    fn new(reports_what_is_there: bool) -> Self {
        Self {
            held: BTreeMap::new(),
            opened: false,
            reports_what_is_there,
        }
    }

    /// The events the collection `document` produces against what has already been
    /// reported: what was not there, what differs, and what is gone.
    fn changes(&mut self, document: &::serde_json::Value) -> Vec<::serde_json::Value> {
        // A collection answers its objects under `items`; a request that addresses ONE
        // object is watched as the one object it answers.
        let items: Vec<::serde_json::Value> = match document.get("items") {
            Some(::serde_json::Value::Array(items)) => items.clone(),
            _ => vec![document.clone()],
        };
        let mut events = Vec::new();
        let mut standing: BTreeMap<String, (u64, ::serde_json::Value)> = BTreeMap::new();
        for item in items.into_iter().take(MAX_WATCHED_OBJECTS) {
            let key = object_key(&item);
            let mark = document_mark(&item);
            let known = self.held.get(&key).map(|(mark, _)| *mark);
            match known {
                // An object that was already reported as it now stands is no change.
                Some(known) if known == mark => {}
                Some(_) => events.push(event(EVENT_MODIFIED, &item)),
                None if self.opened || self.reports_what_is_there => {
                    events.push(event(EVENT_ADDED, &item));
                }
                // The first look of a watch resumed from a revision: what is there is
                // what the client already has, so it is taken as reported.
                None => {}
            }
            standing.insert(key, (mark, item));
        }
        // What is GONE is reported as the object it last stood as, which is what a client
        // reads a removal off.
        for (key, (_, last)) in &self.held {
            if !standing.contains_key(key) {
                events.push(event(EVENT_DELETED, last));
            }
        }
        self.held = standing;
        self.opened = true;
        events
    }
}

impl ::std::fmt::Debug for WatchStream {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("WatchStream")
            .field("path", &self.watched.path)
            .field("reported", &self.reported.held.len())
            .finish_non_exhaustive()
    }
}

impl WatchStream {
    /// The stream that answers `watched` against the cluster keyed `key`.
    #[must_use]
    pub fn new(
        state: ::engine::ServiceState<ServiceStore>,
        auth: Option<AuthPlane>,
        key: (String, String),
        watched: WatchedRequest,
    ) -> Self {
        let held_open_for = watched.held_open_for();
        let now = ::tokio::time::Instant::now();
        let sends_initial_events = watched.sends_initial_events();
        Self {
            // A watch that asked for the collection itself reports what is already there
            // whatever revision it was opened at, which is what that parameter asks for;
            // one that named a revision and did not ask for it is told about what changes
            // after that revision.
            reported: ReportedObjects::new(
                watched.resumed_from().is_none() || sends_initial_events,
            ),
            state,
            auth,
            key,
            watched,
            sends_initial_events,
            next_look: Box::pin(::tokio::time::sleep_until(now + WATCH_POLL_INTERVAL)),
            closes_at: now + held_open_for,
        }
    }

    /// Look at the collection again and answer the events that look produces, or `None`
    /// when there is nothing left to watch: a cluster this store no longer holds, and a
    /// request that is no longer answered with a collection at all.
    fn looked(&mut self) -> Option<Vec<::serde_json::Value>> {
        // The moves the clock owes this cluster's pods, driven exactly as a request
        // drives them: a client that watches makes no further call, and the steps a pod
        // is owed are owed either way.
        drive_pod_clock(&self.state, &self.key);
        let impersonate_groups: Vec<&str> = self
            .watched
            .impersonate_groups
            .iter()
            .map(String::as_str)
            .collect();
        let served = serve(
            &self.state,
            self.auth.as_ref(),
            &self.key,
            &ApiRequest {
                method: &self.watched.method,
                path: &self.watched.path,
                authorization: self.watched.authorization.as_deref(),
                cluster_id: self.watched.cluster_id.as_deref(),
                token_verdict: self.watched.token_verdict,
                oidc_token_signed: self.watched.oidc_token_signed,
                user_agent: self.watched.user_agent.as_deref(),
                query: self.watched.query.as_deref(),
                accept: self.watched.accept.as_deref(),
                impersonate_user: self.watched.impersonate_user.as_deref(),
                impersonate_groups: &impersonate_groups,
                content_type: &self.watched.content_type,
                body: &[],
                agreed_upgrade: None,
            },
        );
        if served.status != ::http::StatusCode::OK.as_u16() {
            return None;
        }
        // The FIRST look is the one that carries the collection as it stands, so the
        // bookmark that ends the initial state belongs after the events of that look.
        let first_look = !self.reported.opened;
        let mut produced = self.reported.changes(&served.document);
        if first_look && self.sends_initial_events {
            produced.push(initial_events_end(&served.document));
        }
        Some(produced)
    }
}

/// ONE event as a client reads it: the change it reports and the object it carries.
#[must_use]
fn event(change: &str, object: &::serde_json::Value) -> ::serde_json::Value {
    ::serde_json::json!({ "type": change, "object": object })
}

/// The BOOKMARK that ends the initial state of a watch the client asked for the
/// collection itself on: an object of the collection's own kind carrying NOTHING but the
/// revision the stream has reached and the annotation that marks the end of that state
/// ([`INITIAL_EVENTS_END_ANNOTATION`]).
///
/// Both values are the collection answer's own — the revision it was read at
/// ([`super::kubernetes_lists::carry_collection_revision`]) and the kind its items are —
/// so the bookmark says where the stream stands rather than carrying a value minted for
/// it. A client that asked for the initial state reads its cache as complete off this one
/// event, and waits for ever for a stream that never writes it.
#[must_use]
fn initial_events_end(collection: &::serde_json::Value) -> ::serde_json::Value {
    let member = |name: &str| {
        collection
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
    };
    let kind = super::kubernetes_lists::item_kind(collection).unwrap_or_else(|| member("kind"));
    let revision = collection
        .get("metadata")
        .and_then(|metadata| metadata.get("resourceVersion"))
        .cloned()
        .unwrap_or_else(|| ::serde_json::json!(""));
    event(
        EVENT_BOOKMARK,
        &::serde_json::json!({
            "apiVersion": member("apiVersion"),
            "kind": kind,
            "metadata": {
                "resourceVersion": revision,
                "annotations": { INITIAL_EVENTS_END_ANNOTATION: "true" },
            },
        }),
    )
}

/// The events `produced` as the bytes of the stream: one JSON document per event, each on
/// its own line, which is how a client reads a stream of them.
#[must_use]
fn written(produced: &[::serde_json::Value]) -> Bytes {
    let mut written = String::new();
    for event in produced {
        written.push_str(&event.to_string());
        written.push('\n');
    }
    Bytes::from(written)
}

/// WHICH object a document is: its own `metadata.uid`, else the namespace and name it is
/// addressed by — so an object re-created under the same name is a different object, as
/// the API server's own identity for one.
#[must_use]
fn object_key(item: &::serde_json::Value) -> String {
    let metadata = item.get("metadata");
    let member = |name: &str| {
        metadata
            .and_then(|metadata| metadata.get(name))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let uid = member("uid");
    if !uid.is_empty() {
        return uid;
    }
    format!("{}/{}", member("namespace"), member("name"))
}

/// WHAT an object stands as, as one value: a mark of the whole document, so an object
/// whose status the cluster recomputed is reported as changed even where the revision it
/// was last written at did not move.
#[must_use]
fn document_mark(item: &::serde_json::Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    item.to_string().hash(&mut hasher);
    hasher.finish()
}

impl ::hyper::body::Body for WatchStream {
    type Data = Bytes;
    type Error = Infallible;

    /// The next events of the stream, waited for between looks.
    ///
    /// Each look takes this service's store for its own read and gives it up again
    /// ([`WatchStream::looked`]), and nothing is held between looks — so a watch held open
    /// blocks no caller. The stream ENDS when the window the client asked for has passed
    /// and when there is no collection left to watch.
    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        loop {
            // The first look is taken at once — a client that opened a watch without
            // naming a revision reads what is there — and every later one after the wait.
            if self.reported.opened {
                match self.next_look.as_mut().poll(context) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(()) => {
                        let next = ::tokio::time::Instant::now() + WATCH_POLL_INTERVAL;
                        self.next_look.as_mut().reset(next);
                    }
                }
            }
            if ::tokio::time::Instant::now() >= self.closes_at {
                return Poll::Ready(None);
            }
            let Some(produced) = self.looked() else {
                return Poll::Ready(None);
            };
            if !produced.is_empty() {
                return Poll::Ready(Some(Ok(Frame::data(written(&produced)))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the event table: the case, the document a look answers, and the
    /// `(change, object name)` pairs that look must report.
    type LookRow<'row> = (&'row str, ::serde_json::Value, &'row [(&'row str, &'row str)]);

    /// RULE: a request asks for the stream with `watch=true`, and the window it is held
    /// open for is the one the client asked for, held to this server's ceiling.
    #[test]
    fn a_watch_is_asked_for_by_the_query() {
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("no query at all", None, false),
            ("a plain list", Some("limit=500"), false),
            ("the stream", Some("watch=true"), true),
            ("the stream, written as one", Some("watch=1"), true),
            (
                "the stream beside the rest of the parameters",
                Some("allowWatchBookmarks=true&resourceVersion=42&watch=true&timeoutSeconds=9"),
                true,
            ),
            ("a watch the client turned off", Some("watch=false"), false),
        ];
        for (case, query, expected) in rows {
            let asked = asked_for_stream(*query);
            assert_eq!(
                asked, *expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
        let windows: &[(&str, Option<&str>, u64)] = &[
            ("the window the client asked for", Some("timeoutSeconds=9"), 9),
            (
                "a window past the ceiling",
                Some("timeoutSeconds=100000"),
                WATCH_TIMEOUT_CEILING.as_secs(),
            ),
            ("no window at all", Some("watch=true"), WATCH_TIMEOUT_CEILING.as_secs()),
            ("a window of nothing", Some("timeoutSeconds=0"), WATCH_TIMEOUT_CEILING.as_secs()),
        ];
        for (case, query, expected) in windows {
            let watched = WatchedRequest {
                method: "GET".to_string(),
                path: "/api/v1/namespaces/team/pods".to_string(),
                query: query.map(str::to_string),
                authorization: None,
                cluster_id: None,
                user_agent: None,
                accept: None,
                impersonate_user: None,
                impersonate_groups: Vec::new(),
                content_type: String::new(),
                token_verdict: TokenVerdict::Unverified,
                oidc_token_signed: false,
            };
            let held = watched.held_open_for().as_secs();
            assert_eq!(
                held, *expected,
                "case {case:?}: expected {expected}s, got {held}s"
            );
        }
    }

    /// RULE: the events a look produces are the changes against what was already
    /// reported — an object that was not there is added, one whose document differs is
    /// modified, one that is gone is deleted, and an unchanged collection produces
    /// nothing.
    #[test]
    fn a_look_reports_what_changed() {
        let listed = |items: ::serde_json::Value| ::serde_json::json!({ "items": items });
        let pod = |name: &str, phase: &str| {
            ::serde_json::json!({
                "kind": "Pod",
                "metadata": { "name": name, "namespace": "team", "uid": format!("uid-{name}") },
                "status": { "phase": phase },
            })
        };
        // What every event of a watch comes out of: the comparison with what was already
        // reported ([`ReportedObjects`]).
        let reported = |produced: &[::serde_json::Value]| -> Vec<(String, String)> {
            produced
                .iter()
                .map(|event| {
                    (
                        event["type"].as_str().unwrap_or_default().to_string(),
                        event["object"]["metadata"]["name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        };
        let mut watch = ReportedObjects::new(true);
        let rows: &[LookRow<'_>] = &[
            (
                "the first look of a watch opened without a revision",
                listed(::serde_json::json!([pod("web", "Pending")])),
                &[("ADDED", "web")],
            ),
            (
                "a collection that did not change",
                listed(::serde_json::json!([pod("web", "Pending")])),
                &[],
            ),
            (
                "an object that changed and one that appeared",
                listed(::serde_json::json!([pod("web", "Running"), pod("side", "Pending")])),
                &[("MODIFIED", "web"), ("ADDED", "side")],
            ),
            (
                "an object that is gone",
                listed(::serde_json::json!([pod("web", "Running")])),
                &[("DELETED", "side")],
            ),
        ];
        for (case, document, expected) in rows {
            let produced = reported(&watch.changes(document));
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(change, name)| ((*change).to_string(), (*name).to_string()))
                .collect();
            assert_eq!(
                produced, expected,
                "case {case:?}: expected {expected:?}, got {produced:?}"
            );
        }
        // A watch RESUMED from a revision is told about what changes after it: the first
        // look reports nothing, and the change after it is reported.
        let mut resumed = ReportedObjects::new(false);
        let first = resumed.changes(&listed(::serde_json::json!([pod("web", "Pending")])));
        assert!(
            first.is_empty(),
            "case \"the first look of a resumed watch\": expected no event, got {first:?}"
        );
        let after = reported(&resumed.changes(&listed(::serde_json::json!([pod(
            "web", "Running"
        )]))));
        assert_eq!(
            after,
            vec![("MODIFIED".to_string(), "web".to_string())],
            "case \"a change after a resumed watch opened\": expected the object reported \
             as modified, got {after:?}"
        );
        // A request that addresses ONE object is watched as the one object it answers.
        let mut single = ReportedObjects::new(true);
        let object = reported(&single.changes(&pod("web", "Pending")));
        assert_eq!(
            object,
            vec![("ADDED".to_string(), "web".to_string())],
            "case \"a watch of one object\": expected that object reported, got {object:?}"
        );
    }
}
